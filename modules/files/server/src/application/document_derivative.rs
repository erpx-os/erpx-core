//! Application for the bounded native document-page derivative command.
//!
//! The handler opens no transaction and reads no HTTP request. Composition
//! supplies the current actor, the owning expense authority and the byte store;
//! the Files adapter owns the attachment head, the replay receipt and the exact
//! derivative/storage effects. One command key fences one transaction boundary,
//! and every validation gate runs before the byte store is touched.
use crate::domain::document_derivative::{
    DERIVATIVE_OPERATION, DerivativeAuthority, DerivativeByteStat, DocumentDerivativeResult,
    DocumentPageInput, DocumentPageSource, stat_matches, validate_page, validate_type,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::commands::{CommandActor, CommandJson, command_fingerprint};
use sha2::{Digest, Sha256};
use std::future::Future;
use std::pin::Pin;

pub type Error = PgTransactionError<BusinessError>;
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "DOCUMENT_NOT_FOUND",
        "The original document is unavailable or changed.",
    )
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "DOCUMENT_PREPARATION_FORBIDDEN",
        "Only the person preparing or reviewing the current stage can prepare document pages.",
    )
}

/// One bounded save-page command. All request-derived facts are normalized by
/// the HTTP adapter; this struct is the only input the application accepts.
#[derive(Clone, Debug)]
pub struct SaveDocumentPage<'a> {
    pub actor: &'a CommandActor,
    pub holding_id: &'a str,
    pub attachment_id: &'a str,
    pub page: u32,
    pub page_count: u32,
    pub original_checksum: &'a str,
    pub bytes: &'a [u8],
    pub key: &'a str,
    pub derivative_id: &'a str,
    pub now: i64,
}

/// Composition-owned owner-unit ports. All SQL stays in the Files adapter; the
/// cross-owner expense authority remains with the owning business owner.
pub struct CommitDerivative<'a, 'b> {
    pub fingerprint: &'a str,
    pub result: &'a DocumentDerivativeResult,
    pub object_key: &'a str,
    pub command: &'a SaveDocumentPage<'b>,
    pub now: i64,
}

pub trait DocumentDerivativePorts<C>: Send + Sync {
    fn read_only(&self) -> bool;
    fn uploads_frozen(&self) -> bool;

    /// Files-owned attachment head, limited to live available expense originals.
    fn attachment<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        attachment_id: &'a str,
    ) -> PgWorkFuture<'a, Option<DocumentPageSource>, BusinessError>;

    /// Retained `paymentExpense` read: draft payment id to its expense id
    /// (`people_payroll_rd_expense_payment_draft_expense_id`), company scoped.
    fn payment_expense<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        payment_id: &'a str,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError>;

    /// Cross-owner expense/payment authority resolved at the composition root.
    fn authority<'a>(
        &'a self,
        c: &'a mut C,
        actor: &'a CommandActor,
        expense_id: &'a str,
        payment_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, DerivativeAuthority, BusinessError>;

    /// Exact prior command receipt; a conflicting key fails closed in the adapter.
    fn replay<'a>(
        &'a self,
        c: &'a mut C,
        actor: &'a CommandActor,
        key: &'a str,
        fingerprint: &'a str,
    ) -> PgWorkFuture<'a, Option<DocumentDerivativeResult>, BusinessError>;

    /// Already-materialized derivative for this page/original pair.
    fn existing<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        attachment_id: &'a str,
        page: u32,
        original_checksum: &'a str,
    ) -> PgWorkFuture<'a, Option<DocumentDerivativeResult>, BusinessError>;

    /// Receipt, document record, derivative row and storage ledger in one unit.
    /// The full authority facts ride along so the adapter evaluates every
    /// retained guard (authority snapshot, claim, payment, evidence,
    /// page-count, storage) inside the committing unit.
    fn commit<'a, 'b>(
        &'a self,
        c: &'a mut C,
        actor: &'a CommandActor,
        authority: &'a DerivativeAuthority,
        call: CommitDerivative<'a, 'b>,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

/// Private immutable byte store. The checksum is computed by the owner, and a
/// failed commit removes the staged object exactly as the retained route did.
///
/// `delete` is replay-safe: removing an already-deleted key succeeds
/// (mirroring idempotent object-store deletes). `stat` reports the stored
/// size and checksum, or `None` when the key is absent; its default fails
/// closed, so a put/delete-only adapter can never authorize a commit until
/// the composition binding implements `stat` for real.
pub trait DocumentDerivativeByteStore: Send + Sync {
    fn put<'a>(&'a self, key: &'a str, bytes: &'a [u8], checksum: &'a str) -> StoreFuture<'a, ()>;
    fn delete<'a>(&'a self, key: &'a str) -> StoreFuture<'a, ()>;
    fn stat<'a>(&'a self, _key: &'a str) -> StoreFuture<'a, Option<DerivativeByteStat>> {
        Box::pin(async {
            Err(unavailable(
                "DOCUMENT_DERIVATIVE_STORE_UNAVAILABLE",
                "The native document writer is unavailable.",
            ))
        })
    }
}

#[derive(Clone, Debug)]
pub struct PreparedDocumentPage {
    pub authority: DerivativeAuthority,
    pub fingerprint: String,
    pub checksum: String,
    pub object_key: String,
    pub result: DocumentDerivativeResult,
}

#[derive(Clone, Debug)]
pub enum PreparedDocumentPageOutcome {
    Ready(PreparedDocumentPage),
    Completed(DocumentDerivativeResult),
}

#[derive(Clone, Debug)]
pub enum DocumentPageCommitOutcome {
    Committed(DocumentDerivativeResult),
    AlreadyCompleted(DocumentDerivativeResult),
}

pub async fn prepare_document_page<C, P>(
    c: &mut C,
    ports: &P,
    command: &SaveDocumentPage<'_>,
) -> Result<PreparedDocumentPageOutcome, Error>
where
    C: Send,
    P: DocumentDerivativePorts<C>,
{
    if ports.read_only() {
        return Err(unavailable(
            "ATTACHMENTS_READ_ONLY",
            "Attachment intake is disabled during rollback. Existing clean bound evidence remains readable.",
        )
        .into());
    }
    if ports.uploads_frozen() {
        return Err(unavailable(
            "ATTACHMENT_UPLOAD_FREEZE",
            "File intake is briefly paused for storage reconciliation.",
        )
        .into());
    }
    let input = DocumentPageInput {
        page: command.page,
        page_count: command.page_count,
        original_checksum: command.original_checksum.to_owned(),
        bytes: command.bytes.to_vec(),
    };
    validate_page(&input)?;
    let source = ports
        .attachment(c, command.actor.company_id.as_str(), command.attachment_id)
        .await?
        .ok_or_else(not_found)?;
    if source.checksum_sha256 != command.original_checksum {
        return Err(not_found().into());
    }
    validate_type(&source, &input)?;
    let payment_id = if source.owner_type == "expense_payment" {
        Some(source.owner_id.as_str())
    } else {
        None
    };
    let expense_id_owned;
    let expense_id: &str = match payment_id {
        Some(payment_id) => {
            expense_id_owned = ports
                .payment_expense(c, command.actor.company_id.as_str(), payment_id)
                .await?
                .ok_or_else(|| {
                    PgTransactionError::Business(BusinessError::new(
                        FailureKind::NotFound,
                        "DOCUMENT_NOT_FOUND",
                        "The document is not in this company.",
                    ))
                })?;
            &expense_id_owned
        }
        None => source.owner_id.as_str(),
    };
    let authority = ports
        .authority(c, command.actor, expense_id, payment_id)
        .await?;
    if !authority.allowed {
        return Err(forbidden().into());
    }
    let checksum = hex::encode(Sha256::digest(command.bytes));
    let input_json = CommandJson::from_serializable(&serde_json::json!({
        "attachmentId": command.attachment_id,
        "page": command.page,
        "pageCount": command.page_count,
        "originalChecksum": command.original_checksum,
        "checksum": checksum,
    }))
    .map_err(|_| {
        BusinessError::invalid("ATTACHMENT_REQUEST_INVALID", "Review the page request.")
    })?;
    let fingerprint = command_fingerprint(
        command.actor,
        DERIVATIVE_OPERATION,
        &authority.expense_id,
        &input_json,
    )?;
    if let Some(prior) = ports
        .replay(c, command.actor, command.key, &fingerprint)
        .await?
    {
        return Ok(PreparedDocumentPageOutcome::Completed(prior));
    }
    if let Some(existing) = ports
        .existing(
            c,
            command.actor.company_id.as_str(),
            command.attachment_id,
            command.page,
            command.original_checksum,
        )
        .await?
    {
        return Ok(PreparedDocumentPageOutcome::Completed(existing));
    }
    let object_key = format!(
        "{}/document-pages/{}",
        command.holding_id, command.derivative_id
    );
    let result = DocumentDerivativeResult {
        id: command.derivative_id.to_owned(),
        page: command.page,
    };
    Ok(PreparedDocumentPageOutcome::Ready(PreparedDocumentPage {
        authority,
        fingerprint,
        checksum,
        object_key,
        result,
    }))
}

pub async fn stage_document_page<S>(
    store: &S,
    prepared: &PreparedDocumentPage,
    bytes: &[u8],
) -> Result<(), BusinessError>
where
    S: DocumentDerivativeByteStore + ?Sized,
{
    store
        .put(&prepared.object_key, bytes, &prepared.checksum)
        .await?;
    match store.stat(&prepared.object_key).await {
        Ok(Some(stat)) if stat_matches(&stat, bytes.len(), &prepared.checksum) => {}
        Ok(_) => {
            let _ = store.delete(&prepared.object_key).await;
            return Err(unavailable(
                "DOCUMENT_DERIVATIVE_STORE_UNAVAILABLE",
                "The native document writer is unavailable.",
            ));
        }
        Err(error) => {
            let _ = store.delete(&prepared.object_key).await;
            return Err(error);
        }
    }
    Ok(())
}

pub async fn commit_document_page<C, P>(
    c: &mut C,
    ports: &P,
    prepared: &PreparedDocumentPage,
    command: &SaveDocumentPage<'_>,
) -> Result<DocumentPageCommitOutcome, Error>
where
    C: Send,
    P: DocumentDerivativePorts<C>,
{
    match prepare_document_page(c, ports, command).await? {
        PreparedDocumentPageOutcome::Completed(prior) => {
            Ok(DocumentPageCommitOutcome::AlreadyCompleted(prior))
        }
        PreparedDocumentPageOutcome::Ready(fresh) => {
            if fresh.fingerprint != prepared.fingerprint
                || fresh.checksum != prepared.checksum
                || fresh.object_key != prepared.object_key
                || fresh.authority != prepared.authority
            {
                return Err(not_found().into());
            }
            ports
                .commit(
                    c,
                    command.actor,
                    &fresh.authority,
                    CommitDerivative {
                        fingerprint: &fresh.fingerprint,
                        result: &fresh.result,
                        object_key: &fresh.object_key,
                        command,
                        now: command.now,
                    },
                )
                .await?;
            Ok(DocumentPageCommitOutcome::Committed(fresh.result))
        }
    }
}

/// Prepare and commit one rendered page. Authority and every gate precede the
/// byte store; a replayed key or an existing derivative never writes bytes.
pub async fn save_document_page<C, P, S>(
    c: &mut C,
    ports: &P,
    store: &S,
    command: &SaveDocumentPage<'_>,
) -> Result<DocumentDerivativeResult, Error>
where
    C: Send,
    P: DocumentDerivativePorts<C>,
    S: DocumentDerivativeByteStore + ?Sized,
{
    let prepared = match prepare_document_page(c, ports, command).await? {
        PreparedDocumentPageOutcome::Completed(prior) => return Ok(prior),
        PreparedDocumentPageOutcome::Ready(prepared) => prepared,
    };
    stage_document_page(store, &prepared, command.bytes).await?;
    match ports
        .commit(
            c,
            command.actor,
            &prepared.authority,
            CommitDerivative {
                fingerprint: &prepared.fingerprint,
                result: &prepared.result,
                object_key: &prepared.object_key,
                command,
                now: command.now,
            },
        )
        .await
    {
        Ok(()) => Ok(prepared.result),
        Err(error) => {
            let _ = store.delete(&prepared.object_key).await;
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};
    use erpx_workflow_server::public::commands::{CommandField, WorkAuthority};
    use std::sync::{Arc, Mutex};

    fn actor() -> CommandActor {
        CommandActor {
            user_id: UserId::new("user-1").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            role: "employee".into(),
            company_id: CompanyId::new("co-1").unwrap(),
            branch_id: CommandField::Omitted,
            department_id: CommandField::Omitted,
            authority: CommandField::Value(WorkAuthority {
                session_id: "session-1".into(),
                revision: 1,
                assignment_version: 1,
            }),
            iam: CommandField::Value(CommandJson::parse("{}").unwrap()),
            assignment_scope_kind: "holding".into(),
            assignment_scope_node_id: None,
        }
    }

    fn command<'a>(actor: &'a CommandActor, checksum: &'a str) -> SaveDocumentPage<'a> {
        SaveDocumentPage {
            actor,
            holding_id: "acme",
            attachment_id: "attachment-1",
            page: 1,
            page_count: 1,
            original_checksum: checksum,
            bytes: &[0xff, 0xd8, 0xff, 0xe0],
            key: "key-00000001",
            derivative_id: "derivative-1",
            now: 7,
        }
    }

    fn future<T: Send + 'static>(
        value: Result<T, BusinessError>,
    ) -> Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'static>> {
        Box::pin(async move { value.map_err(PgTransactionError::Business) })
    }

    struct FakePorts {
        source: DocumentPageSource,
        authority: DerivativeAuthority,
        payment_expense: Option<String>,
        prior: Option<DocumentDerivativeResult>,
        existing: Option<DocumentDerivativeResult>,
        commit_error: bool,
        reads: Arc<Mutex<Vec<String>>>,
    }

    fn logs() -> Arc<Mutex<Vec<String>>> {
        Arc::new(Mutex::new(Vec::new()))
    }

    impl FakePorts {
        fn ok() -> Self {
            Self {
                source: DocumentPageSource {
                    owner_type: "expense_claim".into(),
                    owner_id: "claim-1".into(),
                    checksum_sha256: "a".repeat(64),
                    media_type: "application/pdf".into(),
                },
                authority: DerivativeAuthority {
                    expense_id: "claim-1".into(),
                    version: 1,
                    allowed: true,
                    payment_id: None,
                    workflow_stage: "draft".into(),
                    payment_version: None,
                    evidence_raw: None,
                    evidence_variant: crate::domain::document_derivative::EvidenceVariant::V1,
                    authority_snapshot: "{}".into(),
                    authority_args: vec!["co-1".into(); 7],
                },
                payment_expense: Some("claim-1".into()),
                prior: None,
                existing: None,
                commit_error: false,
                reads: logs(),
            }
        }
    }

    impl DocumentDerivativePorts<()> for FakePorts {
        fn read_only(&self) -> bool {
            false
        }
        fn uploads_frozen(&self) -> bool {
            false
        }
        fn attachment<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, Option<DocumentPageSource>, BusinessError> {
            future(Ok(Some(self.source.clone())))
        }
        fn payment_expense<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
            future(Ok(self.payment_expense.clone()))
        }
        fn authority<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a CommandActor,
            expense_id: &'a str,
            payment_id: Option<&'a str>,
        ) -> PgWorkFuture<'a, DerivativeAuthority, BusinessError> {
            self.reads.lock().unwrap().push(format!(
                "authority:{expense_id}:{}",
                payment_id.unwrap_or("-")
            ));
            future(Ok(self.authority.clone()))
        }
        fn replay<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a CommandActor,
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, Option<DocumentDerivativeResult>, BusinessError> {
            self.reads.lock().unwrap().push("replay".into());
            future(Ok(self.prior.clone()))
        }
        fn existing<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
            _: u32,
            _: &'a str,
        ) -> PgWorkFuture<'a, Option<DocumentDerivativeResult>, BusinessError> {
            future(Ok(self.existing.clone()))
        }
        fn commit<'a, 'b>(
            &'a self,
            _: &'a mut (),
            _: &'a CommandActor,
            authority: &'a DerivativeAuthority,
            _call: CommitDerivative<'a, 'b>,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.reads.lock().unwrap().push(format!(
                "commit:{}:{}",
                authority.expense_id, authority.version
            ));
            if self.commit_error {
                future(Err(unavailable("COMMIT_FAILED", "Commit failed.")))
            } else {
                future(Ok(()))
            }
        }
    }

    struct FakeStore {
        writes: Arc<Mutex<Vec<String>>>,
        objects: Arc<Mutex<std::collections::HashMap<String, (usize, String)>>>,
        stat_override: Option<Option<DerivativeByteStat>>,
    }
    fn fake_store(writes: Arc<Mutex<Vec<String>>>) -> FakeStore {
        FakeStore {
            writes,
            objects: Arc::new(Mutex::new(std::collections::HashMap::new())),
            stat_override: None,
        }
    }
    impl DocumentDerivativeByteStore for FakeStore {
        fn put<'a>(
            &'a self,
            key: &'a str,
            bytes: &'a [u8],
            checksum: &'a str,
        ) -> StoreFuture<'a, ()> {
            self.objects
                .lock()
                .unwrap()
                .insert(key.to_owned(), (bytes.len(), checksum.to_owned()));
            self.writes.lock().unwrap().push(format!("put:{key}"));
            Box::pin(async { Ok(()) })
        }
        fn delete<'a>(&'a self, key: &'a str) -> StoreFuture<'a, ()> {
            self.objects.lock().unwrap().remove(key);
            self.writes.lock().unwrap().push(format!("delete:{key}"));
            Box::pin(async { Ok(()) })
        }
        fn stat<'a>(&'a self, key: &'a str) -> StoreFuture<'a, Option<DerivativeByteStat>> {
            if let Some(forced) = &self.stat_override {
                let forced = forced.clone();
                return Box::pin(async move { Ok(forced) });
            }
            let found = self
                .objects
                .lock()
                .unwrap()
                .get(key)
                .map(|(bytes, checksum)| DerivativeByteStat {
                    bytes: *bytes as u64,
                    checksum_sha256: checksum.clone(),
                });
            Box::pin(async move { Ok(found) })
        }
    }

    /// Put/delete-only store: inherits the fail-closed default `stat`.
    struct PutOnlyStore {
        writes: Arc<Mutex<Vec<String>>>,
    }
    impl DocumentDerivativeByteStore for PutOnlyStore {
        fn put<'a>(&'a self, key: &'a str, _: &'a [u8], _: &'a str) -> StoreFuture<'a, ()> {
            self.writes.lock().unwrap().push(format!("put:{key}"));
            Box::pin(async { Ok(()) })
        }
        fn delete<'a>(&'a self, key: &'a str) -> StoreFuture<'a, ()> {
            self.writes.lock().unwrap().push(format!("delete:{key}"));
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn commits_the_exact_derivative_after_authority() {
        let ports = FakePorts::ok();
        let writes = Arc::new(Mutex::new(Vec::new()));
        let store = fake_store(writes.clone());
        let actor = actor();
        let checksum = "a".repeat(64);
        let result = save_document_page(&mut (), &ports, &store, &command(&actor, &checksum))
            .await
            .unwrap();
        assert_eq!(result.id, "derivative-1");
        assert_eq!(result.page, 1);
        assert_eq!(
            *ports.reads.lock().unwrap(),
            vec!["authority:claim-1:-", "replay", "commit:claim-1:1"]
        );
        assert_eq!(
            *writes.lock().unwrap(),
            vec!["put:acme/document-pages/derivative-1"]
        );
    }

    #[tokio::test]
    async fn replay_never_writes_bytes() {
        let mut ports = FakePorts::ok();
        ports.prior = Some(DocumentDerivativeResult {
            id: "prior".into(),
            page: 1,
        });
        let writes = Arc::new(Mutex::new(Vec::new()));
        let store = fake_store(writes.clone());
        let actor = actor();
        let checksum = "a".repeat(64);
        let result = save_document_page(&mut (), &ports, &store, &command(&actor, &checksum))
            .await
            .unwrap();
        assert_eq!(result.id, "prior");
        assert!(writes.lock().unwrap().is_empty());
        assert_eq!(
            *ports.reads.lock().unwrap(),
            vec!["authority:claim-1:-", "replay"]
        );
    }

    #[tokio::test]
    async fn payment_owner_resolves_expense_before_authority() {
        let mut ports = FakePorts::ok();
        ports.source.owner_type = "expense_payment".into();
        ports.source.owner_id = "pay-1".into();
        let writes = Arc::new(Mutex::new(Vec::new()));
        let store = fake_store(writes.clone());
        let actor = actor();
        let checksum = "a".repeat(64);
        let result = save_document_page(&mut (), &ports, &store, &command(&actor, &checksum))
            .await
            .unwrap();
        assert_eq!(result.id, "derivative-1");
        assert_eq!(
            *ports.reads.lock().unwrap(),
            vec!["authority:claim-1:pay-1", "replay", "commit:claim-1:1"]
        );
    }

    #[tokio::test]
    async fn payment_owner_without_expense_is_not_found_before_authority() {
        let mut ports = FakePorts::ok();
        ports.source.owner_type = "expense_payment".into();
        ports.source.owner_id = "pay-1".into();
        ports.payment_expense = None;
        let writes = Arc::new(Mutex::new(Vec::new()));
        let store = fake_store(writes.clone());
        let actor = actor();
        let checksum = "a".repeat(64);
        let error = save_document_page(&mut (), &ports, &store, &command(&actor, &checksum))
            .await
            .unwrap_err();
        match error {
            PgTransactionError::Business(e) => {
                assert_eq!(e.code, "DOCUMENT_NOT_FOUND");
                assert_eq!(e.message, "The document is not in this company.");
            }
            other => panic!("expected business 404, got {other:?}"),
        }
        assert!(ports.reads.lock().unwrap().is_empty());
        assert!(writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn denied_authority_stops_before_the_byte_store() {
        let mut ports = FakePorts::ok();
        ports.authority.allowed = false;
        let writes = Arc::new(Mutex::new(Vec::new()));
        let store = fake_store(writes.clone());
        let actor = actor();
        let checksum = "a".repeat(64);
        assert!(
            save_document_page(&mut (), &ports, &store, &command(&actor, &checksum))
                .await
                .is_err()
        );
        assert!(writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn failed_commit_removes_the_staged_object() {
        let mut ports = FakePorts::ok();
        ports.commit_error = true;
        let writes = Arc::new(Mutex::new(Vec::new()));
        let store = fake_store(writes.clone());
        let actor = actor();
        let checksum = "a".repeat(64);
        assert!(
            save_document_page(&mut (), &ports, &store, &command(&actor, &checksum))
                .await
                .is_err()
        );
        assert_eq!(
            *writes.lock().unwrap(),
            vec![
                "put:acme/document-pages/derivative-1",
                "delete:acme/document-pages/derivative-1"
            ]
        );
    }

    #[tokio::test]
    async fn stat_mismatch_after_put_deletes_and_never_commits() {
        let ports = FakePorts::ok();
        let writes = Arc::new(Mutex::new(Vec::new()));
        let mut store = fake_store(writes.clone());
        store.stat_override = Some(Some(DerivativeByteStat {
            bytes: 999,
            checksum_sha256: "b".repeat(64),
        }));
        let actor = actor();
        let checksum = "a".repeat(64);
        let error = save_document_page(&mut (), &ports, &store, &command(&actor, &checksum))
            .await
            .unwrap_err();
        match error {
            PgTransactionError::Business(e) => {
                assert_eq!(e.code, "DOCUMENT_DERIVATIVE_STORE_UNAVAILABLE");
            }
            other => panic!("expected store unavailable, got {other:?}"),
        }
        assert_eq!(
            *writes.lock().unwrap(),
            vec![
                "put:acme/document-pages/derivative-1",
                "delete:acme/document-pages/derivative-1"
            ]
        );
        assert_eq!(
            *ports.reads.lock().unwrap(),
            vec!["authority:claim-1:-", "replay"]
        );
    }

    #[tokio::test]
    async fn put_only_store_fails_closed_on_the_default_stat() {
        let ports = FakePorts::ok();
        let writes = Arc::new(Mutex::new(Vec::new()));
        let store = PutOnlyStore {
            writes: writes.clone(),
        };
        let actor = actor();
        let checksum = "a".repeat(64);
        let error = save_document_page(&mut (), &ports, &store, &command(&actor, &checksum))
            .await
            .unwrap_err();
        match error {
            PgTransactionError::Business(e) => {
                assert_eq!(e.code, "DOCUMENT_DERIVATIVE_STORE_UNAVAILABLE");
            }
            other => panic!("expected store unavailable, got {other:?}"),
        }
        assert_eq!(
            *writes.lock().unwrap(),
            vec![
                "put:acme/document-pages/derivative-1",
                "delete:acme/document-pages/derivative-1"
            ]
        );
        assert_eq!(
            *ports.reads.lock().unwrap(),
            vec!["authority:claim-1:-", "replay"]
        );
    }

    #[tokio::test]
    async fn commit_rechecks_replay_before_retaining_the_staged_page() {
        let mut ports = FakePorts::ok();
        let writes = Arc::new(Mutex::new(Vec::new()));
        let store = fake_store(writes.clone());
        let actor = actor();
        let checksum = "a".repeat(64);
        let command = command(&actor, &checksum);
        let prepared = match prepare_document_page(&mut (), &ports, &command)
            .await
            .unwrap()
        {
            PreparedDocumentPageOutcome::Ready(prepared) => prepared,
            PreparedDocumentPageOutcome::Completed(_) => panic!("expected ready"),
        };
        stage_document_page(&store, &prepared, command.bytes)
            .await
            .unwrap();
        ports.prior = Some(DocumentDerivativeResult {
            id: "prior".into(),
            page: 1,
        });
        let outcome = commit_document_page(&mut (), &ports, &prepared, &command)
            .await
            .unwrap();
        match outcome {
            DocumentPageCommitOutcome::AlreadyCompleted(prior) => {
                assert_eq!(prior.id, "prior");
            }
            DocumentPageCommitOutcome::Committed(_) => panic!("expected already completed"),
        }
        assert_eq!(
            *ports.reads.lock().unwrap(),
            vec![
                "authority:claim-1:-",
                "replay",
                "authority:claim-1:-",
                "replay"
            ]
        );
        assert_eq!(
            *writes.lock().unwrap(),
            vec!["put:acme/document-pages/derivative-1"]
        );
    }

    #[tokio::test]
    async fn commit_rejects_authority_drift_after_staging() {
        let mut ports = FakePorts::ok();
        let writes = Arc::new(Mutex::new(Vec::new()));
        let store = fake_store(writes.clone());
        let actor = actor();
        let checksum = "a".repeat(64);
        let command = command(&actor, &checksum);
        let prepared = match prepare_document_page(&mut (), &ports, &command)
            .await
            .unwrap()
        {
            PreparedDocumentPageOutcome::Ready(prepared) => prepared,
            PreparedDocumentPageOutcome::Completed(_) => panic!("expected ready"),
        };
        stage_document_page(&store, &prepared, command.bytes)
            .await
            .unwrap();
        ports.authority.version = 2;
        let error = commit_document_page(&mut (), &ports, &prepared, &command)
            .await
            .unwrap_err();
        match error {
            PgTransactionError::Business(e) => {
                assert_eq!(e.code, "DOCUMENT_NOT_FOUND");
            }
            other => panic!("expected business 404, got {other:?}"),
        }
    }
}
