//! Native Legal upload subpaths for the retained catch-all POST slice:
//! `POST /legal/upload/{id}` (raw bytes), `POST
//! /legal/items/{id}/executed-copies` (multipart) and `POST
//! /legal/documents/{id}/ocr|verify` (TS route branches; records
//! executors `document.import` / `executed.import` / `document.inspect`).
//!
//! Staging (Files attachment set/reserve/complete/scan) runs before the
//! record transaction, exactly as the retained route stages before the
//! native command, behind [`LegalUploadStagingPorts`]: the Files ports
//! are bound by composition (the cust360 pattern) because this crate
//! must not grow a second transaction owner for attachment sets. The
//! record import/inspect writes stay in the PostgreSQL adapter over the
//! existing `PgLegalRecords` command unit. [`FailClosedLegalUploadStagingPorts`]
//! is the default staging binding until composition supplies the Files
//! implementation; its scan-stage failures must map exactly like the
//! retained route (`LEGAL_UPLOAD_REJECTED` 422 for malware, otherwise
//! `LEGAL_SCAN_UNAVAILABLE` 503).
use crate::{
    application::operations::{OperationsError, OperationsFuture},
    domain::auxiliary::LegalAuxiliaryActor,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use std::{future::Future, pin::Pin};

pub type LegalUploadStagingFuture<'a> =
    Pin<Box<dyn Future<Output = Result<String, BusinessError>> + Send + 'a>>;

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, "LEGAL_INVALID", message)
}

fn version_ok(expected_version: i64) -> Result<(), BusinessError> {
    if expected_version > 0 {
        Ok(())
    } else {
        Err(invalid("Use a valid Legal record version."))
    }
}

/// Files attachment staging for one upload, composition-bound. `key` is
/// the command Idempotency-Key; the implementation derives the retained
/// sub-keys (`{key}:set`, `{key}:file`), reserves, completes the upload
/// and scans, returning the clean `attachmentLinkId`. The component
/// reference is `document:{key}` or `executed:{key}` by caller.
pub trait LegalUploadStagingPorts: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    fn stage<'a>(
        &'a self,
        pool: &'a DatabasePool,
        actor: &'a LegalAuxiliaryActor,
        component_ref: &'a str,
        item_id: &'a str,
        expected_version: i64,
        name: &'a str,
        media_type: &'a str,
        bytes: &'a [u8],
        key: &'a str,
    ) -> LegalUploadStagingFuture<'a>;
}

/// Fail-closed staging default: no set is ever created without the real
/// Files binding.
pub struct FailClosedLegalUploadStagingPorts;

impl LegalUploadStagingPorts for FailClosedLegalUploadStagingPorts {
    #[allow(clippy::too_many_arguments)]
    fn stage<'a>(
        &'a self,
        _: &'a DatabasePool,
        _: &'a LegalAuxiliaryActor,
        _: &'a str,
        _: &'a str,
        _: i64,
        _: &'a str,
        _: &'a str,
        _: &'a [u8],
        _: &'a str,
    ) -> LegalUploadStagingFuture<'a> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "LEGAL_SCAN_UNAVAILABLE",
                "The upload could not pass malware scanning.",
            ))
        })
    }
}

/// One serializable Legal upload unit over the records command ports.
/// Every method borrows the caller's connection; none opens an
/// independent transaction.
pub trait LegalUploadPorts {
    #[allow(clippy::too_many_arguments)]
    fn document_import<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        id: &'a str,
        expected_version: i64,
        attachment_link_id: &'a str,
        name: &'a str,
    ) -> OperationsFuture<'a, Value>;
    #[allow(clippy::too_many_arguments)]
    fn executed_import<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        id: &'a str,
        expected_version: i64,
        attachment_link_id: &'a str,
        metadata: &'a Value,
    ) -> OperationsFuture<'a, Value>;
    /// Document-to-item source for inspection: `(item_id, item_version)`
    /// for a document in the actor's Company, when it resolves.
    fn inspection_source<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        document_id: &'a str,
    ) -> OperationsFuture<'a, Option<(String, i64)>>;
    #[allow(clippy::too_many_arguments)]
    fn inspect<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        item_id: &'a str,
        expected_version: i64,
        document_id: &'a str,
        kind: &'a str,
    ) -> OperationsFuture<'a, Value>;
}

pub struct DocumentUploadCommand<'a> {
    pub actor: &'a LegalAuxiliaryActor,
    pub key: &'a CommandKey,
    pub request_hash: &'a str,
    pub id: &'a str,
    pub expected_version: i64,
    pub attachment_link_id: &'a str,
    pub name: &'a str,
}

/// Execute a staged document import (`document.import`).
pub async fn execute_document_upload_command<P: LegalUploadPorts>(
    ports: &mut P,
    req: DocumentUploadCommand<'_>,
) -> Result<Value, OperationsError> {
    let DocumentUploadCommand {
        actor,
        key,
        request_hash,
        id,
        expected_version,
        attachment_link_id,
        name,
    } = req;
    version_ok(expected_version).map_err(OperationsError::from)?;
    ports
        .document_import(
            actor,
            key,
            request_hash,
            id,
            expected_version,
            attachment_link_id,
            name,
        )
        .await
}

pub struct ExecutedCopyCommand<'a> {
    pub actor: &'a LegalAuxiliaryActor,
    pub key: &'a CommandKey,
    pub request_hash: &'a str,
    pub id: &'a str,
    pub expected_version: i64,
    pub attachment_link_id: &'a str,
    pub metadata: &'a Value,
}

/// Execute a staged executed-copy import (`executed.import`).
pub async fn execute_executed_copy_command<P: LegalUploadPorts>(
    ports: &mut P,
    req: ExecutedCopyCommand<'_>,
) -> Result<Value, OperationsError> {
    let ExecutedCopyCommand {
        actor,
        key,
        request_hash,
        id,
        expected_version,
        attachment_link_id,
        metadata,
    } = req;
    version_ok(expected_version).map_err(OperationsError::from)?;
    ports
        .executed_import(
            actor,
            key,
            request_hash,
            id,
            expected_version,
            attachment_link_id,
            metadata,
        )
        .await
}

/// Execute an inspection queue (`document.inspect`): resolve the source
/// item, queue the job, and shape the retained reply
/// `{id: documentId, jobId, state: "queued"}`.
pub async fn execute_inspect_command<P: LegalUploadPorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    document_id: &str,
    kind: &str,
) -> Result<Value, OperationsError> {
    if !matches!(kind, "ocr" | "verify") {
        return Err(invalid("Use a valid Legal inspection kind.").into());
    }
    let (item_id, version) = ports
        .inspection_source(actor, document_id)
        .await?
        .ok_or_else(|| {
            OperationsError::from(BusinessError::new(
                FailureKind::NotFound,
                "LEGAL_NOT_FOUND",
                "Legal document unavailable.",
            ))
        })?;
    let result = ports
        .inspect(
            actor,
            key,
            request_hash,
            &item_id,
            version,
            document_id,
            kind,
        )
        .await?;
    let job_id = result.get("jobId").and_then(Value::as_str).ok_or_else(|| {
        OperationsError::from(BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_UNAVAILABLE",
            "The Legal inspection result is unavailable.",
        ))
    })?;
    Ok(json!({"id": document_id, "jobId": job_id, "state": "queued"}))
}

#[cfg(test)]
mod tests {
    use super::*;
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
            permissions: vec!["legal.read".into(), "legal.edit".into()],
        }
    }

    fn code(error: &OperationsError) -> &'static str {
        match error {
            OperationsError::Business(error) => error.code,
            OperationsError::Persistence(_) => "persistence",
        }
    }

    #[derive(Default)]
    struct Fake {
        calls: Vec<&'static str>,
        source: Option<(String, i64)>,
    }

    impl LegalUploadPorts for Fake {
        fn document_import<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a CommandKey,
            _: &'a str,
            id: &'a str,
            expected_version: i64,
            _: &'a str,
            _: &'a str,
        ) -> OperationsFuture<'a, Value> {
            self.calls.push("document_import");
            let result = json!({"id": id, "version": expected_version + 1});
            Box::pin(async move { Ok(result) })
        }
        fn executed_import<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a CommandKey,
            _: &'a str,
            id: &'a str,
            expected_version: i64,
            _: &'a str,
            _: &'a Value,
        ) -> OperationsFuture<'a, Value> {
            self.calls.push("executed_import");
            let result = json!({"id": id, "version": expected_version + 1});
            Box::pin(async move { Ok(result) })
        }
        fn inspection_source<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
        ) -> OperationsFuture<'a, Option<(String, i64)>> {
            self.calls.push("source");
            let source = self.source.clone();
            Box::pin(async move { Ok(source) })
        }
        fn inspect<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a CommandKey,
            _: &'a str,
            _: &'a str,
            _: i64,
            _: &'a str,
            _: &'a str,
        ) -> OperationsFuture<'a, Value> {
            self.calls.push("inspect");
            Box::pin(async move { Ok(json!({"id": "item-1", "version": 3, "jobId": "job-1"})) })
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("upload-key-000001").unwrap()
    }

    #[tokio::test]
    async fn upload_commands_delegate_with_version_gate() {
        let mut ports = Fake::default();
        let bad = execute_document_upload_command(
            &mut ports,
            DocumentUploadCommand {
                actor: &actor(),
                key: &key(),
                request_hash: "hash",
                id: "item-1",
                expected_version: 0,
                attachment_link_id: "link-1",
                name: "Doc",
            },
        )
        .await
        .unwrap_err();
        assert_eq!(code(&bad), "LEGAL_INVALID");
        assert!(ports.calls.is_empty());

        let result = execute_document_upload_command(
            &mut ports,
            DocumentUploadCommand {
                actor: &actor(),
                key: &key(),
                request_hash: "hash",
                id: "item-1",
                expected_version: 2,
                attachment_link_id: "link-1",
                name: "Doc",
            },
        )
        .await
        .unwrap();
        assert_eq!(result["version"], 3);
        let result = execute_executed_copy_command(
            &mut ports,
            ExecutedCopyCommand {
                actor: &actor(),
                key: &key(),
                request_hash: "hash",
                id: "item-1",
                expected_version: 3,
                attachment_link_id: "link-2",
                metadata: &json!({"signers": []}),
            },
        )
        .await
        .unwrap();
        assert_eq!(result["version"], 4);
        assert_eq!(ports.calls, ["document_import", "executed_import"]);
    }

    #[tokio::test]
    async fn inspect_shapes_the_retained_reply_and_fails_closed() {
        let mut ports = Fake {
            source: Some(("item-1".into(), 2)),
            ..Fake::default()
        };
        let result = execute_inspect_command(&mut ports, &actor(), &key(), "hash", "doc-1", "ocr")
            .await
            .unwrap();
        assert_eq!(
            result,
            json!({"id": "doc-1", "jobId": "job-1", "state": "queued"})
        );

        let mut missing = Fake::default();
        let error =
            execute_inspect_command(&mut missing, &actor(), &key(), "hash", "doc-9", "verify")
                .await
                .unwrap_err();
        assert_eq!(code(&error), "LEGAL_NOT_FOUND");

        let error =
            execute_inspect_command(&mut missing, &actor(), &key(), "hash", "doc-1", "scan")
                .await
                .unwrap_err();
        assert_eq!(code(&error), "LEGAL_INVALID");
    }
}
