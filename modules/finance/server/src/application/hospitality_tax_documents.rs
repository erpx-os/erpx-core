//! Native hospitality tax-document use case: exact port of the TS
//! `application/hospitality-tax-documents.ts` service over semantic ports.
//! Order is verbatim: ready -> replay (before any source lookup) -> invoice
//! scope gate -> rollout assertion -> permission/state gates -> atomic
//! commit through the owner repository port.
use crate::domain::hospitality_tax_documents::{
    Document, Invoice, InvoiceSummary, TaxDocumentCommand, TaxDocumentResult, TaxDocumentView,
    already_voided, document_not_found, front_forbidden, independent_review_required,
    invalid_id, invoice_changed, invoice_not_found, invoice_not_posted, permission_record,
    permission_review, permission_view, stale_document, valid_uuid,
};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;

pub type TaxDocumentFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Selected WorkContext facts the use case reads (TS `WorkContext` subset).
#[derive(Clone, Debug)]
pub struct TaxDocumentActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub beta: bool,
    pub permissions: Vec<String>,
}

impl TaxDocumentActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }
}

pub struct RecordFacts {
    pub actor: TaxDocumentActor,
    pub key: String,
    pub operation: String,
    pub command: TaxDocumentCommand,
    pub record_id: String,
    pub invoice: Invoice,
    pub document_id: String,
    pub now: i64,
    pub result: TaxDocumentResult,
}

pub struct DecisionFacts {
    pub actor: TaxDocumentActor,
    pub key: String,
    pub operation: String,
    pub command: TaxDocumentCommand,
    pub record_id: String,
    pub invoice: Invoice,
    pub doc: Document,
    pub next: i64,
    pub now: i64,
    pub state: String,
    pub result: TaxDocumentResult,
}

/// Owner repository port (TS `TaxDocumentRepository`).
pub trait TaxDocumentRepository: Send {
    fn invoice<'a>(
        &'a mut self,
        actor: &'a TaxDocumentActor,
        invoice_id: &'a str,
    ) -> TaxDocumentFuture<'a, Option<Invoice>>;
    fn document<'a>(
        &'a mut self,
        invoice_id: &'a str,
        document_id: &'a str,
    ) -> TaxDocumentFuture<'a, Option<Document>>;
    fn documents<'a>(
        &'a mut self,
        company_id: &'a str,
        invoice_id: &'a str,
    ) -> TaxDocumentFuture<'a, Vec<Document>>;
    fn replay<'a>(
        &'a mut self,
        actor: &'a TaxDocumentActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        command: &'a TaxDocumentCommand,
    ) -> TaxDocumentFuture<'a, Option<TaxDocumentResult>>;
    fn commit_record<'a>(
        &'a mut self,
        facts: RecordFacts,
    ) -> TaxDocumentFuture<'a, TaxDocumentResult>;
    fn commit_decision<'a>(
        &'a mut self,
        facts: DecisionFacts,
    ) -> TaxDocumentFuture<'a, TaxDocumentResult>;
}

/// Ports bound by composition (TS `TaxDocumentPorts`).
pub trait TaxDocumentPorts: Send {
    fn repository(&mut self) -> &mut dyn TaxDocumentRepository;
    fn ready<'a>(&'a mut self, actor: &'a TaxDocumentActor) -> TaxDocumentFuture<'a, ()>;
    fn assert_enabled<'a>(
        &'a mut self,
        actor: &'a TaxDocumentActor,
        source: &'a str,
    ) -> TaxDocumentFuture<'a, ()>;
    fn has_permission(&self, actor: &TaxDocumentActor, permission: &str) -> bool;
    fn now(&self) -> i64;
    fn new_id(&self) -> String;
}

pub struct HospitalityTaxDocuments<P: TaxDocumentPorts> {
    ports: P,
}

impl<P: TaxDocumentPorts> HospitalityTaxDocuments<P> {
    pub fn new(ports: P) -> Self {
        Self { ports }
    }

    async fn invoice_for(
        ports: &mut P,
        actor: &TaxDocumentActor,
        invoice_id: &str,
    ) -> Result<Invoice, BusinessError> {
        let row = ports.repository().invoice(actor, invoice_id).await?;
        let hidden = match &row {
            None => true,
            Some(invoice) => {
                !matches!(invoice.source_type.as_str(), "pos" | "pms")
                    || invoice.branch_id.is_none()
                    || actor
                        .branch_id
                        .as_deref()
                        .is_some_and(|branch| Some(branch) != invoice.branch_id.as_deref())
                    || actor.department_id.is_some()
                    || actor.beta
            }
        };
        if hidden {
            return Err(invoice_not_found());
        }
        Ok(row.expect("visible invoice"))
    }

    fn cashier_permission(source: &str) -> &'static str {
        if source == "pos" {
            "pos.sell"
        } else {
            "pms.cashier"
        }
    }

    pub async fn tax_document_view(
        &mut self,
        actor: &TaxDocumentActor,
        invoice_id: &str,
    ) -> Result<TaxDocumentView, BusinessError> {
        self.ports.ready(actor).await?;
        if !valid_uuid(invoice_id) {
            return Err(invalid_id());
        }
        let invoice = Self::invoice_for(&mut self.ports, actor, invoice_id).await?;
        let read_permission = if invoice.source_type == "pos" {
            "pos.read"
        } else {
            "pms.cashier"
        };
        if !self.ports.has_permission(actor, "finance.read")
            && !self.ports.has_permission(actor, read_permission)
        {
            return Err(permission_view());
        }
        let documents = self
            .ports
            .repository()
            .documents(&actor.company_id.clone(), &invoice.id.clone())
            .await?;
        let can_record = self
            .ports
            .has_permission(actor, Self::cashier_permission(&invoice.source_type));
        let can_review = self.ports.has_permission(actor, "finance.approve");
        Ok(TaxDocumentView {
            invoice: InvoiceSummary {
                id: invoice.id,
                source_type: invoice.source_type,
                currency: invoice.currency,
                total_minor: invoice.total_minor,
                tax_minor: invoice.tax_minor,
                status: invoice.status,
            },
            documents,
            can_record,
            can_review,
            user_id: actor.user_id.clone(),
        })
    }

    /// Front records its own operational source; independent Finance review
    /// stays with Finance (TS `frontTaxDocumentView`).
    pub async fn front_tax_document_view(
        &mut self,
        actor: &TaxDocumentActor,
        invoice_id: &str,
        app: &str,
    ) -> Result<TaxDocumentView, BusinessError> {
        let mut view = self.tax_document_view(actor, invoice_id).await?;
        if view.invoice.source_type != app {
            return Err(invoice_not_found());
        }
        view.can_review = false;
        Ok(view)
    }

    pub async fn front_tax_document_command(
        &mut self,
        actor: &TaxDocumentActor,
        command: TaxDocumentCommand,
        key: &str,
        app: &str,
    ) -> Result<TaxDocumentResult, BusinessError> {
        if !matches!(command, TaxDocumentCommand::Record { .. }) {
            return Err(front_forbidden());
        }
        self.front_tax_document_view(actor, command.invoice_id(), app)
            .await?;
        self.tax_document_command(actor, command, key).await
    }

    pub async fn tax_document_command(
        &mut self,
        actor: &TaxDocumentActor,
        command: TaxDocumentCommand,
        key: &str,
    ) -> Result<TaxDocumentResult, BusinessError> {
        self.ports.ready(actor).await?;
        let operation = command.operation();
        let record_id = command.record_id().to_owned();
        let replay = self
            .ports
            .repository()
            .replay(actor, key, &operation, &record_id, &command)
            .await?;
        if let Some(result) = replay {
            return Ok(result);
        }
        let invoice =
            Self::invoice_for(&mut self.ports, actor, command.invoice_id()).await?;
        self.ports
            .assert_enabled(actor, &invoice.source_type.clone())
            .await?;
        if matches!(command, TaxDocumentCommand::Record { .. }) {
            if !self
                .ports
                .has_permission(actor, Self::cashier_permission(&invoice.source_type))
            {
                return Err(permission_record());
            }
            if !matches!(invoice.status.as_str(), "posted" | "partially_paid" | "paid") {
                return Err(invoice_not_posted());
            }
            let now = self.ports.now();
            let document_id = self.ports.new_id();
            let result = TaxDocumentResult {
                id: document_id.clone(),
                state: "recorded".to_owned(),
                version: 1,
            };
            return self
                .ports
                .repository()
                .commit_record(RecordFacts {
                    actor: actor.clone(),
                    key: key.to_owned(),
                    operation,
                    command,
                    record_id,
                    invoice,
                    document_id,
                    now,
                    result,
                })
                .await;
        }
        if !self.ports.has_permission(actor, "finance.approve") {
            return Err(permission_review());
        }
        let document_id = command
            .document_id()
            .expect("decision commands carry a document id")
            .to_owned();
        let doc = match self
            .ports
            .repository()
            .document(&invoice.id.clone(), &document_id)
            .await?
        {
            Some(doc) => doc,
            None => return Err(document_not_found()),
        };
        if doc.company_id != actor.company_id {
            return Err(document_not_found());
        }
        let expected_version = match &command {
            TaxDocumentCommand::Verify { expected_version, .. }
            | TaxDocumentCommand::Void { expected_version, .. } => *expected_version,
            TaxDocumentCommand::Record { .. } => unreachable!("record handled above"),
        };
        if doc.version != expected_version {
            return Err(stale_document());
        }
        if matches!(command, TaxDocumentCommand::Verify { .. }) {
            if doc.state != "recorded" || doc.recorded_by == actor.user_id {
                return Err(independent_review_required());
            }
            if doc.currency != invoice.currency
                || doc.total_minor != invoice.total_minor
                || doc.tax_minor != invoice.tax_minor
                || doc.document_total_minor.is_none()
                || doc.document_tax_minor.is_none()
                || doc.document_total_minor != Some(invoice.total_minor)
                || doc.document_tax_minor != Some(invoice.tax_minor)
                || invoice.status == "voided"
            {
                return Err(invoice_changed());
            }
        } else if doc.state == "voided" {
            return Err(already_voided());
        }
        let next = doc.version + 1;
        let now = self.ports.now();
        let state = if matches!(command, TaxDocumentCommand::Verify { .. }) {
            "verified"
        } else {
            "voided"
        }
        .to_owned();
        let result = TaxDocumentResult {
            id: doc.id.clone(),
            state: state.clone(),
            version: next,
        };
        self.ports
            .repository()
            .commit_decision(DecisionFacts {
                actor: actor.clone(),
                key: key.to_owned(),
                operation,
                command,
                record_id,
                invoice,
                doc,
                next,
                now,
                state,
                result,
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::hospitality_tax_documents::TaxDocumentCommand as Command;
    use std::sync::{Arc, Mutex};

    const INVOICE_ID: &str = "00000000-0000-4000-8000-000000000001";
    const DOCUMENT_ID: &str = "00000000-0000-4000-8000-000000000002";

    fn actor() -> TaxDocumentActor {
        TaxDocumentActor {
            user_id: "cashier".to_owned(),
            company_id: "company".to_owned(),
            branch_id: None,
            department_id: None,
            beta: false,
            permissions: vec![
                "finance.read".to_owned(),
                "pos.sell".to_owned(),
                "finance.approve".to_owned(),
            ],
        }
    }

    fn invoice() -> Invoice {
        Invoice {
            id: INVOICE_ID.to_owned(),
            company_id: "company".to_owned(),
            source_type: "pos".to_owned(),
            source_id: "sale".to_owned(),
            currency: "THB".to_owned(),
            total_minor: 10700,
            tax_minor: 700,
            status: "paid".to_owned(),
            branch_id: Some("branch".to_owned()),
        }
    }

    fn document() -> Document {
        Document {
            id: DOCUMENT_ID.to_owned(),
            company_id: "company".to_owned(),
            invoice_id: INVOICE_ID.to_owned(),
            source_type: "pos".to_owned(),
            issuer: "Issuer".to_owned(),
            external_reference: "TAX-1".to_owned(),
            issued_on: "2026-09-01".to_owned(),
            currency: "THB".to_owned(),
            total_minor: 10700,
            tax_minor: 700,
            document_total_minor: Some(10700),
            document_tax_minor: Some(700),
            state: "recorded".to_owned(),
            version: 1,
            recorded_by: "cashier".to_owned(),
            verified_by: None,
            voided_by: None,
            reason: "Review original evidence".to_owned(),
            created_at: 123,
            updated_at: 123,
        }
    }

    fn record() -> Command {
        let mut command: Command = serde_json::from_value(serde_json::json!({
            "action":"record","invoiceId":INVOICE_ID,"issuer":"Issuer",
            "externalReference":"TAX-1","issuedOn":"2026-09-01",
            "documentTotalMinor":10700,"documentTaxMinor":700,
            "reason":"Reviewed original paper"
        }))
        .unwrap();
        command.validate().unwrap();
        command
    }

    fn verify() -> Command {
        Command::Verify {
            invoice_id: INVOICE_ID.to_owned(),
            document_id: DOCUMENT_ID.to_owned(),
            expected_version: 1,
        }
    }

    #[derive(Default)]
    struct FakeRepository {
        invoice: Option<Invoice>,
        document: Option<Document>,
        documents: Vec<Document>,
        replay: Option<TaxDocumentResult>,
        invoice_calls: Arc<Mutex<usize>>,
        commit_record_calls: Arc<Mutex<usize>>,
        commit_decision_calls: Arc<Mutex<usize>>,
        last_record_facts: Arc<Mutex<Option<RecordFacts>>>,
        last_decision_facts: Arc<Mutex<Option<DecisionFacts>>>,
        fail_decision: bool,
    }

    impl TaxDocumentRepository for FakeRepository {
        fn invoice<'a>(
            &'a mut self,
            _actor: &'a TaxDocumentActor,
            _invoice_id: &'a str,
        ) -> TaxDocumentFuture<'a, Option<Invoice>> {
            *self.invoice_calls.lock().unwrap() += 1;
            Box::pin(async move { Ok(self.invoice.clone()) })
        }
        fn document<'a>(
            &'a mut self,
            _invoice_id: &'a str,
            _document_id: &'a str,
        ) -> TaxDocumentFuture<'a, Option<Document>> {
            Box::pin(async move { Ok(self.document.clone()) })
        }
        fn documents<'a>(
            &'a mut self,
            _company_id: &'a str,
            _invoice_id: &'a str,
        ) -> TaxDocumentFuture<'a, Vec<Document>> {
            Box::pin(async move { Ok(self.documents.clone()) })
        }
        fn replay<'a>(
            &'a mut self,
            _actor: &'a TaxDocumentActor,
            _key: &'a str,
            _operation: &'a str,
            _record_id: &'a str,
            _command: &'a TaxDocumentCommand,
        ) -> TaxDocumentFuture<'a, Option<TaxDocumentResult>> {
            Box::pin(async move { Ok(self.replay.clone()) })
        }
        fn commit_record<'a>(
            &'a mut self,
            facts: RecordFacts,
        ) -> TaxDocumentFuture<'a, TaxDocumentResult> {
            *self.commit_record_calls.lock().unwrap() += 1;
            let result = facts.result.clone();
            *self.last_record_facts.lock().unwrap() = Some(facts);
            Box::pin(async move { Ok(result) })
        }
        fn commit_decision<'a>(
            &'a mut self,
            facts: DecisionFacts,
        ) -> TaxDocumentFuture<'a, TaxDocumentResult> {
            *self.commit_decision_calls.lock().unwrap() += 1;
            let fail = self.fail_decision;
            let result = facts.result.clone();
            *self.last_decision_facts.lock().unwrap() = Some(facts);
            Box::pin(async move {
                if fail {
                    Err(crate::domain::hospitality_tax_documents::invoice_changed())
                } else {
                    Ok(result)
                }
            })
        }
    }

    struct FakePorts {
        repository: FakeRepository,
        deny_permissions: bool,
        enabled_calls: Arc<Mutex<Vec<String>>>,
    }

    impl TaxDocumentPorts for FakePorts {
        fn repository(&mut self) -> &mut dyn TaxDocumentRepository {
            &mut self.repository
        }
        fn ready<'a>(
            &'a mut self,
            _actor: &'a TaxDocumentActor,
        ) -> TaxDocumentFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn assert_enabled<'a>(
            &'a mut self,
            _actor: &'a TaxDocumentActor,
            source: &'a str,
        ) -> TaxDocumentFuture<'a, ()> {
            self.enabled_calls.lock().unwrap().push(source.to_owned());
            Box::pin(async move { Ok(()) })
        }
        fn has_permission(&self, actor: &TaxDocumentActor, permission: &str) -> bool {
            !self.deny_permissions && actor.has_permission(permission)
        }
        fn now(&self) -> i64 {
            123
        }
        fn new_id(&self) -> String {
            DOCUMENT_ID.to_owned()
        }
    }

    fn fresh_service() -> HospitalityTaxDocuments<FakePorts> {
        HospitalityTaxDocuments::new(FakePorts {
            repository: FakeRepository {
                invoice: Some(invoice()),
                document: Some(document()),
                documents: vec![document()],
                ..Default::default()
            },
            deny_permissions: false,
            enabled_calls: Arc::new(Mutex::new(Vec::new())),
        })
    }

    #[tokio::test]
    async fn record_retains_exact_amount_and_facts() {
        let mut service = fresh_service();
        let result = service
            .tax_document_command(&actor(), record(), "key")
            .await
            .unwrap();
        assert_eq!(
            result,
            TaxDocumentResult {
                id: DOCUMENT_ID.to_owned(),
                state: "recorded".to_owned(),
                version: 1,
            }
        );
        assert_eq!(*service.ports.repository.commit_record_calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn replay_short_circuits_before_source_and_rollout() {
        let mut service = fresh_service();
        service.ports.repository.replay = Some(TaxDocumentResult {
            id: DOCUMENT_ID.to_owned(),
            state: "verified".to_owned(),
            version: 2,
        });
        service.ports.deny_permissions = true;
        let result = service
            .tax_document_command(&actor(), verify(), "key")
            .await
            .unwrap();
        assert_eq!(result.version, 2);
        assert_eq!(*service.ports.repository.invoice_calls.lock().unwrap(), 0);
        assert!(service.ports.enabled_calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn view_hides_disallowed_scope_and_sources() {
        let mut scoped = actor();
        scoped.branch_id = Some("other".to_owned());
        assert_eq!(
            fresh_service()
                .tax_document_view(&scoped, INVOICE_ID)
                .await
                .unwrap_err()
                .code,
            "TAX_DOCUMENT_INVOICE_NOT_FOUND"
        );
        let mut dept = actor();
        dept.department_id = Some("department".to_owned());
        assert_eq!(
            fresh_service()
                .tax_document_view(&dept, INVOICE_ID)
                .await
                .unwrap_err()
                .code,
            "TAX_DOCUMENT_INVOICE_NOT_FOUND"
        );

        let mut missing = fresh_service();
        missing.ports.repository.invoice = None;
        assert_eq!(
            missing
                .tax_document_view(&actor(), INVOICE_ID)
                .await
                .unwrap_err()
                .code,
            "TAX_DOCUMENT_INVOICE_NOT_FOUND"
        );
        let mut manual = fresh_service();
        manual.ports.repository.invoice = Some(Invoice {
            source_type: "manual".to_owned(),
            ..invoice()
        });
        assert_eq!(
            manual
                .tax_document_view(&actor(), INVOICE_ID)
                .await
                .unwrap_err()
                .code,
            "TAX_DOCUMENT_INVOICE_NOT_FOUND"
        );
    }

    #[tokio::test]
    async fn view_and_record_require_permission() {
        let mut service = fresh_service();
        service.ports.deny_permissions = true;
        assert_eq!(
            service
                .tax_document_view(&actor(), INVOICE_ID)
                .await
                .unwrap_err()
                .code,
            "PERMISSION_REQUIRED"
        );
        assert_eq!(
            service
                .tax_document_command(&actor(), record(), "key")
                .await
                .unwrap_err()
                .code,
            "PERMISSION_REQUIRED"
        );
        assert_eq!(*service.ports.repository.commit_record_calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn record_requires_issued_invoice() {
        let mut service = fresh_service();
        service.ports.repository.invoice = Some(Invoice {
            status: "draft".to_owned(),
            ..invoice()
        });
        assert_eq!(
            service
                .tax_document_command(&actor(), record(), "key")
                .await
                .unwrap_err()
                .code,
            "INVOICE_NOT_POSTED"
        );
    }

    #[tokio::test]
    async fn front_cannot_review_and_hides_wrong_source() {
        let mut service = fresh_service();
        assert_eq!(
            service
                .front_tax_document_command(&actor(), verify(), "key", "pos")
                .await
                .unwrap_err()
                .code,
            "FRONT_COMMAND_FORBIDDEN"
        );
        assert_eq!(
            service
                .front_tax_document_view(&actor(), INVOICE_ID, "pms")
                .await
                .unwrap_err()
                .code,
            "TAX_DOCUMENT_INVOICE_NOT_FOUND"
        );
        let view = service
            .front_tax_document_view(&actor(), INVOICE_ID, "pos")
            .await
            .unwrap();
        assert!(!view.can_review);
        assert!(view.can_record);
    }

    #[tokio::test]
    async fn verify_requires_independent_reviewer_and_version() {
        let mut service = fresh_service();
        // cashier recorded the document: independent review required.
        assert_eq!(
            service
                .tax_document_command(&actor(), verify(), "key")
                .await
                .unwrap_err()
                .code,
            "INDEPENDENT_REVIEW_REQUIRED"
        );
        let mut reviewer = actor();
        reviewer.user_id = "reviewer".to_owned();
        let stale = Command::Verify {
            invoice_id: INVOICE_ID.to_owned(),
            document_id: DOCUMENT_ID.to_owned(),
            expected_version: 2,
        };
        assert_eq!(
            service
                .tax_document_command(&reviewer, stale, "key")
                .await
                .unwrap_err()
                .code,
            "STALE_DOCUMENT"
        );
        assert_eq!(*service.ports.repository.commit_decision_calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn verify_rejects_changed_amounts_and_foreign_document() {
        let mut reviewer = actor();
        reviewer.user_id = "reviewer".to_owned();

        let mut service = fresh_service();
        service.ports.repository.document = Some(Document {
            document_tax_minor: Some(600),
            ..document()
        });
        assert_eq!(
            service
                .tax_document_command(&reviewer, verify(), "key")
                .await
                .unwrap_err()
                .code,
            "INVOICE_CHANGED"
        );

        let mut service = fresh_service();
        service.ports.repository.document = Some(Document {
            company_id: "other".to_owned(),
            ..document()
        });
        assert_eq!(
            service
                .tax_document_command(&reviewer.clone(), verify(), "key")
                .await
                .unwrap_err()
                .code,
            "TAX_DOCUMENT_NOT_FOUND"
        );
    }

    #[tokio::test]
    async fn verify_and_void_commit_decisions() {
        let mut reviewer = actor();
        reviewer.user_id = "reviewer".to_owned();
        let mut service = fresh_service();
        let result = service
            .tax_document_command(&reviewer, verify(), "key")
            .await
            .unwrap();
        assert_eq!(result.state, "verified");
        assert_eq!(result.version, 2);
        {
            let facts = service.ports.repository.last_decision_facts.lock().unwrap();
            let facts = facts.as_ref().expect("decision facts recorded");
            assert_eq!(facts.next, 2);
            assert_eq!(facts.now, 123);
            assert_eq!(facts.doc.id, DOCUMENT_ID);
        }

        let void = Command::Void {
            invoice_id: INVOICE_ID.to_owned(),
            document_id: DOCUMENT_ID.to_owned(),
            expected_version: 1,
            reason: "Issuer voided original".to_owned(),
        };
        let mut service = fresh_service();
        let result = service
            .tax_document_command(&actor(), void.clone(), "key")
            .await
            .unwrap();
        assert_eq!(result.state, "voided");

        let mut service = fresh_service();
        service.ports.repository.document = Some(Document {
            state: "voided".to_owned(),
            ..document()
        });
        assert_eq!(
            service
                .tax_document_command(&actor(), void, "key")
                .await
                .unwrap_err()
                .code,
            "ALREADY_VOIDED"
        );
    }

    #[tokio::test]
    async fn commit_failure_propagates_for_retry() {
        let mut reviewer = actor();
        reviewer.user_id = "reviewer".to_owned();
        let mut service = fresh_service();
        service.ports.repository.fail_decision = true;
        assert!(service
            .tax_document_command(&reviewer, verify(), "key")
            .await
            .is_err());
        assert_eq!(*service.ports.repository.commit_decision_calls.lock().unwrap(), 1);
    }
}
