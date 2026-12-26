//! Native Legal evidence preservation for `source.attach` (TS sources
//! `application/sources.ts` `createLegalPreservationApplication` over
//! `domain/sources.ts`, bound in `adapters/legal/sources.ts`
//! `preserveAttachment`).
//!
//! The retained unit reads the source attachment, proves the cross-owner
//! source record, copies the clean bytes into a new Legal document
//! version under the command key, then records the collaboration file
//! preservation. Every cross-owner read (records employee request,
//! operations staff task, people-payroll expense/leave/expense payment,
//! finance invoice payment), the Files content read and the
//! collaboration preservation write are composition-owned behind
//! [`LegalSourcePorts`]: this crate cannot depend on those owners. The
//! composition implementation runs all ports on the one serializable
//! Holding transaction (files advisory lock first) and re-checks the
//! Legal source witness before commit, mirroring
//! `inLegalAttachmentPreservationUnit`; [`FailClosedLegalSourcePorts`]
//! is the default until that binding lands.
use crate::{
    application::operations::{OperationsError, OperationsFuture},
    domain::{
        auxiliary::LegalAuxiliaryActor, legal_records::LegalRecord, legal_records::sha256_hex,
    },
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};

pub const SOURCE_ATTACH_OPERATION: &str = "legal.document.upload";
pub const SOURCE_BYTES_LIMIT: usize = 10 * 1024 * 1024;
const EDIT_PERMISSION: &str = "legal.edit";

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, "LEGAL_INVALID", message)
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_UNAVAILABLE",
        "The Legal source service is unavailable.",
    )
}

/// One source attachment row, exactly as the Files preservation source
/// read returns it (TS `LegalPreservedSource`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalPreservedSource {
    pub object_key: String,
    pub media_type: String,
    pub original_name: String,
    pub owner_type: String,
    pub owner_id: String,
    pub checksum_sha256: String,
    pub source_state: String,
    pub attachment_link_id: Option<String>,
}

/// The retained `source.attach` input (`legalPreservationInput`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalSourceAttachCommand {
    pub id: String,
    pub expected_version: i64,
    pub attachment_id: String,
}

pub fn parse_source_attach_command(raw: &Value) -> Result<LegalSourceAttachCommand, BusinessError> {
    if raw.get("action").and_then(Value::as_str) != Some("source.attach") {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Unknown Legal action.",
        ));
    }
    let text = |field: &str| {
        raw.get(field)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| invalid("Use a valid Legal source attach request."))
    };
    let expected_version = raw
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .ok_or_else(|| invalid("Use a valid Legal source attach request."))?;
    Ok(LegalSourceAttachCommand {
        id: text("id")?,
        expected_version,
        attachment_id: text("attachmentId")?,
    })
}

/// One preservation unit. Every method borrows the caller's connection
/// and files store as bound by composition; none opens an independent
/// transaction. Owner reads succeed only when the cross-owner record is
/// readable by the actor in the retained scope (the TS bindings return
/// the record and throw on any denial).
pub trait LegalSourcePorts {
    fn access<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        permission: &'a str,
    ) -> OperationsFuture<'a, LegalRecord>;
    fn lock_files<'a>(&'a mut self, actor: &'a LegalAuxiliaryActor) -> OperationsFuture<'a, ()>;
    fn source<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        attachment_id: &'a str,
    ) -> OperationsFuture<'a, Option<LegalPreservedSource>>;
    fn owner_request<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> OperationsFuture<'a, ()>;
    fn owner_task<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> OperationsFuture<'a, ()>;
    fn owner_expense<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> OperationsFuture<'a, ()>;
    fn owner_leave<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> OperationsFuture<'a, ()>;
    fn owner_expense_payment<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> OperationsFuture<'a, ()>;
    fn owner_invoice_payment<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> OperationsFuture<'a, ()>;
    fn content<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        attachment_link_id: &'a str,
    ) -> OperationsFuture<'a, Vec<u8>>;
    fn file<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        object_key: &'a str,
    ) -> OperationsFuture<'a, Option<Vec<u8>>>;
    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        id: &'a str,
        command: &'a Value,
    ) -> OperationsFuture<'a, Option<Value>>;
    #[allow(clippy::too_many_arguments)]
    fn upload<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        expected_version: i64,
        name: &'a str,
        media_type: &'a str,
        bytes: &'a [u8],
        key: &'a CommandKey,
    ) -> OperationsFuture<'a, Value>;
    fn preserve<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        source_id: &'a str,
        row: &'a LegalPreservedSource,
        now: i64,
    ) -> OperationsFuture<'a, ()>;
    /// The retained post-write witness: the preserved Legal destination
    /// still resolves for this Company.
    fn witness<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> OperationsFuture<'a, bool>;
}

/// Fail-closed default ports until composition binds the cross-owner,
/// Files and collaboration reads. Every call fails `LEGAL_UNAVAILABLE`,
/// so a mount without the real binding can never preserve evidence.
pub struct FailClosedLegalSourcePorts;

macro_rules! fail_closed {
    ($name:ident, $ret:ty) => {
        fn $name<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
        ) -> OperationsFuture<'a, $ret> {
            Box::pin(async move { Err(OperationsError::from(unavailable())) })
        }
    };
}

impl LegalSourcePorts for FailClosedLegalSourcePorts {
    fn access<'a>(
        &'a mut self,
        _: &'a LegalAuxiliaryActor,
        _: &'a str,
        _: &'a str,
    ) -> OperationsFuture<'a, LegalRecord> {
        Box::pin(async move { Err(OperationsError::from(unavailable())) })
    }
    fn lock_files<'a>(&'a mut self, _: &'a LegalAuxiliaryActor) -> OperationsFuture<'a, ()> {
        Box::pin(async move { Err(OperationsError::from(unavailable())) })
    }
    fn source<'a>(
        &'a mut self,
        _: &'a LegalAuxiliaryActor,
        _: &'a str,
    ) -> OperationsFuture<'a, Option<LegalPreservedSource>> {
        Box::pin(async move { Err(OperationsError::from(unavailable())) })
    }
    fail_closed!(owner_request, ());
    fail_closed!(owner_task, ());
    fail_closed!(owner_expense, ());
    fail_closed!(owner_leave, ());
    fail_closed!(owner_expense_payment, ());
    fail_closed!(owner_invoice_payment, ());
    fn content<'a>(
        &'a mut self,
        _: &'a LegalAuxiliaryActor,
        _: &'a str,
    ) -> OperationsFuture<'a, Vec<u8>> {
        Box::pin(async move { Err(OperationsError::from(unavailable())) })
    }
    fn file<'a>(
        &'a mut self,
        _: &'a LegalAuxiliaryActor,
        _: &'a str,
    ) -> OperationsFuture<'a, Option<Vec<u8>>> {
        Box::pin(async move { Err(OperationsError::from(unavailable())) })
    }
    fn replay<'a>(
        &'a mut self,
        _: &'a CommandKey,
        _: &'a str,
        _: &'a str,
        _: &'a Value,
    ) -> OperationsFuture<'a, Option<Value>> {
        Box::pin(async move { Err(OperationsError::from(unavailable())) })
    }
    #[allow(clippy::too_many_arguments)]
    fn upload<'a>(
        &'a mut self,
        _: &'a LegalAuxiliaryActor,
        _: &'a str,
        _: i64,
        _: &'a str,
        _: &'a str,
        _: &'a [u8],
        _: &'a CommandKey,
    ) -> OperationsFuture<'a, Value> {
        Box::pin(async move { Err(OperationsError::from(unavailable())) })
    }
    fn preserve<'a>(
        &'a mut self,
        _: &'a LegalAuxiliaryActor,
        _: &'a str,
        _: &'a str,
        _: &'a LegalPreservedSource,
        _: i64,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move { Err(OperationsError::from(unavailable())) })
    }
    fn witness<'a>(
        &'a mut self,
        _: &'a LegalAuxiliaryActor,
        _: &'a str,
    ) -> OperationsFuture<'a, bool> {
        Box::pin(async move { Err(OperationsError::from(unavailable())) })
    }
}

/// Execute `source.attach` in the retained order: rollback gate,
/// `legal.edit` access, files lock, source row, cross-owner proof,
/// clean-link gate, bounded bytes with checksum, replay, upload,
/// preserve, witness. `read_only`/`readable` are the Files attachment
/// feature flags composition binds per target.
pub struct SourceAttach<'a> {
    pub actor: &'a LegalAuxiliaryActor,
    pub key: &'a CommandKey,
    pub request_hash: &'a str,
    pub raw: &'a Value,
    pub now: i64,
    pub read_only: bool,
    pub readable: bool,
}

pub async fn execute_source_attach_command<P: LegalSourcePorts>(
    ports: &mut P,
    req: SourceAttach<'_>,
) -> Result<Value, OperationsError> {
    let SourceAttach {
        actor,
        key,
        request_hash,
        raw,
        now,
        read_only,
        readable,
    } = req;
    let command = parse_source_attach_command(raw).map_err(OperationsError::from)?;
    if read_only {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "ATTACHMENTS_READ_ONLY",
            "Attachment preservation is disabled during attachment rollback.",
        )
        .into());
    }
    ports.access(actor, &command.id, EDIT_PERMISSION).await?;
    ports.lock_files(actor).await?;
    let row = ports
        .source(actor, &command.attachment_id)
        .await?
        .ok_or_else(|| {
            OperationsError::from(BusinessError::new(
                FailureKind::NotFound,
                "LEGAL_SOURCE_NOT_FOUND",
                "Source attachment unavailable.",
            ))
        })?;
    match row.owner_type.as_str() {
        "employee_request" => ports.owner_request(actor, &row.owner_id).await?,
        "staff_task" => ports.owner_task(actor, &row.owner_id).await?,
        "expense_claim" => ports.owner_expense(actor, &row.owner_id).await?,
        "leave_request" => ports.owner_leave(actor, &row.owner_id).await?,
        "expense_payment" => ports.owner_expense_payment(actor, &row.owner_id).await?,
        "invoice_payment" => ports.owner_invoice_payment(actor, &row.owner_id).await?,
        _ => {
            return Err(invalid(
                "This attachment owner is not supported for evidence preservation.",
            )
            .into());
        }
    }
    if readable && (row.source_state != "available" || row.attachment_link_id.is_none()) {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "LEGAL_SOURCE_NOT_FOUND",
            "Source attachment is not available through an authorized clean file link.",
        )
        .into());
    }
    let bytes = if readable {
        match row.attachment_link_id.as_deref() {
            Some(link_id) => Some(ports.content(actor, link_id).await?),
            None => ports.file(actor, &row.object_key).await?,
        }
    } else {
        ports.file(actor, &row.object_key).await?
    };
    let Some(bytes) = bytes.filter(|bytes| bytes.len() <= SOURCE_BYTES_LIMIT) else {
        return Err(invalid("Source file unavailable or larger than 10 MB.").into());
    };
    let checksum = sha256_hex(&bytes);
    if checksum != row.checksum_sha256 {
        return Err(invalid("Source checksum mismatch.").into());
    }
    let replay_command = json!({
        "id": command.id,
        "version": command.expected_version,
        "name": row.original_name,
        "type": row.media_type,
        "checksum": checksum,
    });
    if let Some(prior) = ports
        .replay(key, request_hash, &command.id, &replay_command)
        .await?
    {
        return Ok(prior);
    }
    let result = ports
        .upload(
            actor,
            &command.id,
            command.expected_version,
            &row.original_name,
            &row.media_type,
            &bytes,
            key,
        )
        .await?;
    ports
        .preserve(actor, &command.id, &command.attachment_id, &row, now)
        .await?;
    if !ports.witness(actor, &command.id).await? {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "LEGAL_SOURCE_CHANGED",
            "The preserved Legal destination is unavailable.",
        )
        .into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::legal_records::LegalRecord as Record;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};

    fn actor() -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user-1").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".into(),
            permissions: vec!["legal.edit".into()],
        }
    }

    fn code(error: &OperationsError) -> &'static str {
        match error {
            OperationsError::Business(error) => error.code,
            OperationsError::Persistence(_) => "persistence",
        }
    }

    fn source_row(owner_type: &str, bytes: &[u8]) -> LegalPreservedSource {
        LegalPreservedSource {
            object_key: "objects/key-1".into(),
            media_type: "application/pdf".into(),
            original_name: "signed.pdf".into(),
            owner_type: owner_type.into(),
            owner_id: "owner-1".into(),
            checksum_sha256: sha256_hex(bytes),
            source_state: "available".into(),
            attachment_link_id: Some("link-1".into()),
        }
    }

    #[derive(Default)]
    struct Fake {
        calls: Vec<&'static str>,
        row: Option<LegalPreservedSource>,
        bytes: Vec<u8>,
        witness: bool,
    }

    impl LegalSourcePorts for Fake {
        fn access<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: &'a str,
        ) -> OperationsFuture<'a, Record> {
            self.calls.push("access");
            Box::pin(async move {
                Ok(Record {
                    id: "item-1".into(),
                    company_id: "company-1".into(),
                    branch_id: None,
                    department_id: None,
                    kind: "contract".into(),
                    title: "Contract".into(),
                    description: String::new(),
                    classification: "internal".into(),
                    country: "TH".into(),
                    jurisdiction: "Thailand".into(),
                    language: "th".into(),
                    currency: "THB".into(),
                    timezone: "Asia/Bangkok".into(),
                    priority: "normal".into(),
                    due_date: None,
                    owner_id: "user-1".into(),
                    created_by: "user-1".into(),
                    state: "draft".into(),
                    version: 1,
                    created_at: 0,
                    updated_at: 0,
                    data: json!({}),
                })
            })
        }
        fn lock_files<'a>(&'a mut self, _: &'a LegalAuxiliaryActor) -> OperationsFuture<'a, ()> {
            self.calls.push("lock");
            Box::pin(async move { Ok(()) })
        }
        fn source<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
        ) -> OperationsFuture<'a, Option<LegalPreservedSource>> {
            self.calls.push("source");
            let row = self.row.clone();
            Box::pin(async move { Ok(row) })
        }
        fn owner_request<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("owner_request");
            Box::pin(async move { Ok(()) })
        }
        fn owner_task<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("owner_task");
            Box::pin(async move { Ok(()) })
        }
        fn owner_expense<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("owner_expense");
            Box::pin(async move { Ok(()) })
        }
        fn owner_leave<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("owner_leave");
            Box::pin(async move { Ok(()) })
        }
        fn owner_expense_payment<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("owner_expense_payment");
            Box::pin(async move { Ok(()) })
        }
        fn owner_invoice_payment<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("owner_invoice_payment");
            Box::pin(async move { Ok(()) })
        }
        fn content<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
        ) -> OperationsFuture<'a, Vec<u8>> {
            self.calls.push("content");
            let bytes = self.bytes.clone();
            Box::pin(async move { Ok(bytes) })
        }
        fn file<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
        ) -> OperationsFuture<'a, Option<Vec<u8>>> {
            self.calls.push("file");
            let bytes = self.bytes.clone();
            Box::pin(async move { Ok(Some(bytes)) })
        }
        fn replay<'a>(
            &'a mut self,
            _: &'a CommandKey,
            _: &'a str,
            _: &'a str,
            _: &'a Value,
        ) -> OperationsFuture<'a, Option<Value>> {
            self.calls.push("replay");
            Box::pin(async move { Ok(None) })
        }
        fn upload<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            id: &'a str,
            version: i64,
            _: &'a str,
            _: &'a str,
            _: &'a [u8],
            _: &'a CommandKey,
        ) -> OperationsFuture<'a, Value> {
            self.calls.push("upload");
            let result = json!({"id": id, "version": version + 1});
            Box::pin(async move { Ok(result) })
        }
        fn preserve<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: &'a str,
            _: &'a LegalPreservedSource,
            _: i64,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("preserve");
            Box::pin(async move { Ok(()) })
        }
        fn witness<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
        ) -> OperationsFuture<'a, bool> {
            self.calls.push("witness");
            let witness = self.witness;
            Box::pin(async move { Ok(witness) })
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("source-attach-key-1").unwrap()
    }

    fn raw() -> Value {
        json!({
            "action": "source.attach", "id": "item-1",
            "expectedVersion": 1, "attachmentId": "attachment-1"
        })
    }

    #[tokio::test]
    async fn happy_path_proves_owner_then_uploads_and_preserves() {
        let bytes = b"pdf-bytes".to_vec();
        let mut ports = Fake {
            row: Some(source_row("expense_claim", &bytes)),
            bytes,
            witness: true,
            ..Fake::default()
        };
        let result = execute_source_attach_command(
            &mut ports,
            SourceAttach {
                actor: &actor(),
                key: &key(),
                request_hash: "hash",
                raw: &raw(),
                now: 1000,
                read_only: false,
                readable: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(result["version"], 2);
        assert_eq!(
            ports.calls,
            [
                "access",
                "lock",
                "source",
                "owner_expense",
                "content",
                "replay",
                "upload",
                "preserve",
                "witness"
            ]
        );
    }

    #[tokio::test]
    async fn unsupported_owner_and_checksum_fail_before_replay() {
        let bytes = b"pdf-bytes".to_vec();
        let mut ports = Fake {
            row: Some(source_row("customer_avatar", &bytes)),
            bytes: bytes.clone(),
            witness: true,
            ..Fake::default()
        };
        let error = execute_source_attach_command(
            &mut ports,
            SourceAttach {
                actor: &actor(),
                key: &key(),
                request_hash: "hash",
                raw: &raw(),
                now: 1000,
                read_only: false,
                readable: true,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(code(&error), "LEGAL_INVALID");
        assert!(!ports.calls.contains(&"replay"));

        let mut bad = source_row("staff_task", &bytes);
        bad.checksum_sha256 = "0".repeat(64);
        let mut ports = Fake {
            row: Some(bad),
            bytes,
            witness: true,
            ..Fake::default()
        };
        let error = execute_source_attach_command(
            &mut ports,
            SourceAttach {
                actor: &actor(),
                key: &key(),
                request_hash: "hash",
                raw: &raw(),
                now: 1000,
                read_only: false,
                readable: true,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(code(&error), "LEGAL_INVALID");
        assert!(!ports.calls.contains(&"upload"));
    }

    #[tokio::test]
    async fn read_only_gate_and_fail_closed_default_stop_early() {
        let mut ports = Fake::default();
        let error = execute_source_attach_command(
            &mut ports,
            SourceAttach {
                actor: &actor(),
                key: &key(),
                request_hash: "hash",
                raw: &raw(),
                now: 1000,
                read_only: true,
                readable: true,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(code(&error), "ATTACHMENTS_READ_ONLY");
        assert!(ports.calls.is_empty());

        let mut closed = FailClosedLegalSourcePorts;
        let error = execute_source_attach_command(
            &mut closed,
            SourceAttach {
                actor: &actor(),
                key: &key(),
                request_hash: "hash",
                raw: &raw(),
                now: 1000,
                read_only: false,
                readable: false,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(code(&error), "LEGAL_UNAVAILABLE");
    }
}
