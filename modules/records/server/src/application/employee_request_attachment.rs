//! Records-owned employee-request attachment contract on the shared
//! business-evidence port. No storage, transaction or authority is here: the
//! Files owner unit supplies a port bound to the caller's serializable unit.
use crate::application::employee_request_source::{
    EmployeeRequestSourcePort, PreparedEmployeeRequestSource, prepare_employee_request_source,
};
use crate::domain::employee_request_attachment::{
    AttachmentAction, COMPONENT_KIND, EVIDENCE_FIELD, EmployeeRequestAttachmentFacts, TARGET_TYPE,
    binding_id,
};
use crate::domain::employee_request_source::EmployeeRequestScope;
use crate::application::business_evidence::{
    BusinessEvidenceFilesPort, BusinessEvidenceRequest, prepare_business_evidence,
};
use crate::domain::business_evidence::EvidenceContext;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Map, Value};

pub struct EmployeeRequestAttachmentRequest {
    pub attachment_set_ids: Vec<String>,
    pub action: AttachmentAction,
    pub request_id: String,
    pub expected_version: i64,
    pub command_id: String,
}

impl EmployeeRequestAttachmentRequest {
    /// Parse the owner action's `attachmentSetIds`. Empty input intentionally
    /// bypasses Files; a forbidden action never reaches the Files port.
    pub fn new(
        action: &str,
        attachment_set_ids: Vec<String>,
        request_id: String,
        expected_version: i64,
        command_id: String,
    ) -> Result<Option<Self>, BusinessError> {
        let Some(action) = AttachmentAction::parse(action, &attachment_set_ids)? else {
            return Ok(None);
        };
        if request_id.is_empty()
            || expected_version < 1
            || command_id.is_empty()
        {
            return Err(BusinessError::invalid(
                "REQUEST_ATTACHMENT_INVALID",
                "Choose a current request and command for this file binding.",
            ));
        }
        Ok(Some(Self {
            attachment_set_ids,
            action,
            request_id,
            expected_version,
            command_id,
        }))
    }

    pub fn binding_id(&self) -> String {
        binding_id(&self.request_id, self.action, self.expected_version + 1)
    }

    fn business_request(&self) -> BusinessEvidenceRequest {
        let component_ref = self.action.component_ref();
        let contexts = self
            .action
            .purposes()
            .iter()
            .map(|purpose| EvidenceContext {
                purpose_key: (*purpose).to_owned(),
                component_kind: COMPONENT_KIND.to_owned(),
                component_ref: Some(component_ref.clone()),
            })
            .collect();
        BusinessEvidenceRequest {
            attachment_set_ids: self.attachment_set_ids.clone(),
            target_types: vec![TARGET_TYPE.to_owned()],
            contexts,
            target_id: self.request_id.clone(),
            expected_target_version: self.expected_version,
            command_id: self.command_id.clone(),
            binding_type: self.action.binding_type().to_owned(),
            binding_id: self.binding_id(),
            linked_transit_id: None,
            linked_transit_version: None,
        }
    }
}

/// Event evidence retained by the native submit/resolve command when files are
/// bound. The same field is written by the replaced TS writer.
pub fn attachment_evidence(set_ids: &[String]) -> Value {
    let mut evidence = Map::new();
    evidence.insert(EVIDENCE_FIELD.to_owned(), Value::from(set_ids.to_vec()));
    Value::Object(evidence)
}

/// Attachment-read facts prepared inside the caller's owner unit, with the
/// retained source witness still available for evidence-guard revalidation
/// after deferred effects.
#[derive(Debug)]
pub struct PreparedEmployeeRequestAttachmentFacts<W> {
    pub facts: EmployeeRequestAttachmentFacts,
    prepared: PreparedEmployeeRequestSource<W>,
}

impl<W> PreparedEmployeeRequestAttachmentFacts<W> {
    pub async fn require_current<P: EmployeeRequestSourcePort<Witness = W>>(
        &self,
        port: &mut P,
    ) -> Result<(), P::Error> {
        self.prepared.require_current(port).await
    }
}

/// Read the Records-owned attachment facts for one employee request through
/// the caller's retained source port (validated id, selected-work scope and
/// row shape, exactly as the purchase-source witness). Visibility and
/// approver eligibility are **not** decided here: the composition authority
/// applies `requestAccess` on the same unit, then runs the pure
/// upload-purpose decision on the returned facts.
pub async fn prepare_employee_request_attachment_read<P: EmployeeRequestSourcePort>(
    port: &mut P,
    scope: &EmployeeRequestScope,
    id: &str,
) -> Result<PreparedEmployeeRequestAttachmentFacts<P::Witness>, P::Error> {
    let prepared = prepare_employee_request_source(port, scope, id).await?;
    let facts = EmployeeRequestAttachmentFacts::from_row(&prepared.request);
    Ok(PreparedEmployeeRequestAttachmentFacts { facts, prepared })
}

/// Invoke the existing Files binding/commit port inside the caller's owner unit.
pub async fn prepare_employee_request_attachment<P: BusinessEvidenceFilesPort>(
    port: &mut P,
    request: EmployeeRequestAttachmentRequest,
) -> Result<Option<P::Prepared>, P::Error> {
    let business = request.business_request();
    prepare_business_evidence(port, business).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_submit_to_the_retained_binding_contract() {
        let request = EmployeeRequestAttachmentRequest::new(
            "submit",
            vec!["set-1".to_owned()],
            "request-1".to_owned(),
            1,
            "key-1".to_owned(),
        )
        .unwrap()
        .unwrap();
        let business = request.business_request();
        assert_eq!(business.target_types, [TARGET_TYPE]);
        assert_eq!(business.binding_type, "request_submission");
        assert_eq!(business.binding_id, "request-1:submit:2");
        assert_eq!(business.contexts.len(), 2);
        assert!(business.contexts.iter().all(|c| c.component_kind == COMPONENT_KIND
            && c.component_ref.as_deref() == Some("request:submit")));
        assert_eq!(
            attachment_evidence(&request.attachment_set_ids)[EVIDENCE_FIELD],
            serde_json::json!(["set-1"])
        );
    }

    #[test]
    fn maps_resolve_to_the_fulfillment_contract() {
        let request = EmployeeRequestAttachmentRequest::new(
            "resolve",
            vec!["set-2".to_owned()],
            "request-1".to_owned(),
            3,
            "key-2".to_owned(),
        )
        .unwrap()
        .unwrap();
        let business = request.business_request();
        assert_eq!(business.binding_type, "request_fulfillment");
        assert_eq!(business.binding_id, "request-1:resolve:4");
        assert_eq!(business.contexts.len(), 1);
        assert_eq!(business.contexts[0].purpose_key, "fulfillment");
    }

    use crate::domain::employee_request_source::{
        EmployeeRequestGuard, EmployeeRequestRow, guard_for, require_current,
    };
    use erpx_platform_shared_server::public::FailureKind;
    use std::future::Future;
    use std::pin::Pin;

    fn request_row(category: &str, state: &str) -> EmployeeRequestRow {
        EmployeeRequestRow {
            id: "request-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            kind: "service".into(),
            category: category.into(),
            state: state.into(),
            version: 3,
            evidence_version: 2,
            items_json: "[]".into(),
            approval_json: "{\"decision\":\"pending\"}".into(),
            title: "Help".into(),
            currency: "".into(),
            requester_user_id: "requester".into(),
            created_by: "creator".into(),
            team_id: Some("team".into()),
            assignee_user_id: Some("handler".into()),
            purchase_order_id: None,
            updated_at: 42,
            needed_date: None,
            blocked_reason: None,
        }
    }

    fn request_scope() -> EmployeeRequestScope {
        EmployeeRequestScope {
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
        }
    }

    struct FakeSourcePort {
        row: Option<EmployeeRequestRow>,
        current: Option<EmployeeRequestRow>,
    }

    impl EmployeeRequestSourcePort for FakeSourcePort {
        type Error = BusinessError;
        type Witness = EmployeeRequestGuard;

        #[allow(refining_impl_trait)]
        fn read_request(
            &mut self,
            _scope: &EmployeeRequestScope,
            _id: &str,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<(EmployeeRequestRow, Self::Witness), Self::Error>>
                    + Send
                    + '_,
            >,
        > {
            let row = self.row.clone();
            Box::pin(async move {
                row.map(|row| (row.clone(), guard_for(&row)))
                    .ok_or_else(|| {
                        BusinessError::new(
                            FailureKind::NotFound,
                            "REQUEST_NOT_FOUND",
                            "Request not found.",
                        )
                    })
            })
        }

        #[allow(refining_impl_trait)]
        fn require_current(
            &mut self,
            witness: &Self::Witness,
        ) -> Pin<Box<dyn Future<Output = Result<(), Self::Error>> + Send + '_>> {
            let current = self.current.clone();
            let witness = witness.clone();
            Box::pin(async move {
                let row = current.ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::NotFound,
                        "REQUEST_NOT_FOUND",
                        "Request not found.",
                    )
                })?;
                require_current(&witness, &row, &request_scope())
            })
        }
    }

    #[tokio::test]
    async fn attachment_read_prepares_facts_under_the_evidence_guard() {
        let row = request_row("it", "in_progress");
        let mut port = FakeSourcePort {
            row: Some(row.clone()),
            current: Some(row.clone()),
        };
        let prepared =
            prepare_employee_request_attachment_read(&mut port, &request_scope(), "request-1")
                .await
                .unwrap();
        assert_eq!(prepared.facts.company_id, "company");
        assert_eq!(prepared.facts.branch_id.as_deref(), Some("branch"));
        assert_eq!(prepared.facts.category, "it");
        assert_eq!(prepared.facts.state, "in_progress");
        assert_eq!(prepared.facts.version, 3);
        assert_eq!(prepared.facts.evidence_version, 2);
        assert_eq!(prepared.facts.requester_user_id, "requester");
        assert_eq!(prepared.facts.team_id.as_deref(), Some("team"));
        assert_eq!(prepared.facts.assignee_user_id.as_deref(), Some("handler"));
        assert_eq!(prepared.facts.guard, guard_for(&row));
        prepared.require_current(&mut port).await.unwrap();
    }

    #[tokio::test]
    async fn attachment_read_denies_foreign_and_missing_requests() {
        // Visibility/scope denial: a foreign-company row the port returns is
        // rejected as not found, never trusted as present.
        let mut foreign = request_row("it", "draft");
        foreign.company_id = "foreign".into();
        let mut port = FakeSourcePort {
            row: Some(foreign),
            current: None,
        };
        assert_eq!(
            prepare_employee_request_attachment_read(&mut port, &request_scope(), "request-1")
                .await
                .unwrap_err()
                .code,
            "REQUEST_NOT_FOUND"
        );
        let mut port = FakeSourcePort {
            row: None,
            current: None,
        };
        let denied =
            prepare_employee_request_attachment_read(&mut port, &request_scope(), "request-1")
                .await
                .unwrap_err();
        assert_eq!(denied.kind, FailureKind::NotFound);
        assert_eq!(denied.code, "REQUEST_NOT_FOUND");
    }

    #[tokio::test]
    async fn evidence_guard_detects_version_and_evidence_drift() {
        for drift in [
            |row: &mut EmployeeRequestRow| row.version += 1,
            |row: &mut EmployeeRequestRow| row.evidence_version += 1,
            |row: &mut EmployeeRequestRow| row.state = "resolved".into(),
        ] {
            let row = request_row("it", "in_progress");
            let mut drifted = row.clone();
            drift(&mut drifted);
            let mut port = FakeSourcePort {
                row: Some(row),
                current: Some(drifted),
            };
            let prepared =
                prepare_employee_request_attachment_read(&mut port, &request_scope(), "request-1")
                    .await
                    .unwrap();
            assert_eq!(
                prepared.require_current(&mut port).await.unwrap_err().code,
                "VERSION_CONFLICT"
            );
        }
    }
}
