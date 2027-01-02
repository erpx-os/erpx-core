//! Workflow approval oversight use cases.
//!
//! Composition supplies the live Account/Holding/Company authority. These use
//! cases authorize the owner read before any repository call, keep the exact
//! Company, and revalidate every persisted row before presentation. They never
//! open a transaction, resolve a session or read an HTTP request.
use crate::domain::approval_oversight::{
    ApprovalEvidence, ApprovalEvidenceQuery, ApprovalOversightActor, ApprovalQueue, source_invalid,
    validate_actor, validate_evidence, validate_queue,
};
use erpx_platform_shared_server::public::BusinessError;
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;

pub type ApprovalOversightFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait ApprovalOversightRepository {
    type Error: From<BusinessError>;

    fn open_queue<'a>(
        &'a mut self,
        actor: &'a ApprovalOversightActor,
        now: i64,
    ) -> ApprovalOversightFuture<
        'a,
        Vec<crate::domain::approval_oversight::ApprovalQueueRow>,
        Self::Error,
    >;

    fn evidence<'a>(
        &'a mut self,
        actor: &'a ApprovalOversightActor,
        query: &'a ApprovalEvidenceQuery,
        now: i64,
    ) -> ApprovalOversightFuture<'a, Option<ApprovalEvidence>, Self::Error>;
}

/// Bounded open queue for the approval administration issue list.
pub async fn approval_queue<R: ApprovalOversightRepository>(
    repository: &mut R,
    actor: &ApprovalOversightActor,
    now: i64,
) -> Result<ApprovalQueue, R::Error> {
    validate_actor(actor)?;
    let rows = repository.open_queue(actor, now).await?;
    let mut queue = validate_queue(rows, actor)?;
    queue.evaluated_at = now;
    Ok(queue)
}

/// Immutable approval and command evidence for one Company record.
pub async fn approval_evidence<R: ApprovalOversightRepository>(
    repository: &mut R,
    actor: &ApprovalOversightActor,
    query: &ApprovalEvidenceQuery,
    now: i64,
) -> Result<Option<serde_json::Value>, R::Error> {
    validate_actor(actor)?;
    let evidence = repository.evidence(actor, query, now).await?;
    let Some(evidence) = evidence else {
        return Ok(None);
    };
    let evidence = validate_evidence(evidence, actor, query)?;
    verify_binding(&evidence)?;
    Ok(Some(serde_json::json!({
        "evaluatedAt": now,
        "approval": {
            "instance": evidence.instance,
            "steps": evidence.steps,
            "history": evidence.history,
            "receipts": evidence.receipts,
            "audit": evidence.audit,
            "outbox": evidence.outbox,
        }
    })))
}

/// Typed form used by the owner-local HTTP backend. Keeping the queue typed
/// avoids re-reading JSON in transport tests; the evidence view is already a
/// bounded value because its nested arrays are validated above.
pub async fn approval_queue_value<R: ApprovalOversightRepository>(
    repository: &mut R,
    actor: &ApprovalOversightActor,
    now: i64,
) -> Result<serde_json::Value, R::Error> {
    let queue = approval_queue(repository, actor, now).await?;
    Ok(serde_json::json!({
        "evaluatedAt": queue.evaluated_at,
        "approvals": queue.approvals,
    }))
}

fn verify_binding(evidence: &ApprovalEvidence) -> Result<(), BusinessError> {
    let actors: BTreeSet<(&str, &str)> = evidence
        .history
        .iter()
        .map(|decision| (decision.command_id.as_str(), decision.actor_user_id.as_str()))
        .collect();
    for receipt in &evidence.receipts {
        if !actors.contains(&(receipt.command_id.as_str(), receipt.actor_id.as_str())) {
            return Err(source_invalid());
        }
    }
    for event in &evidence.audit {
        if !actors.contains(&(event.command_id.as_str(), event.actor_id.as_str())) {
            return Err(source_invalid());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::approval_oversight::{
        ApprovalAuditEvent, ApprovalCommandReceipt, ApprovalEvidenceDecision,
        ApprovalEvidenceInstance, ApprovalEvidenceStep, ApprovalOutboxEvent, ApprovalQueueRow,
    };
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};

    fn actor() -> ApprovalOversightActor {
        ApprovalOversightActor {
            user_id: UserId::new("oversight-admin").unwrap(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company-a").unwrap(),
            branch_id: None,
            department_id: None,
            assignment_id: AssignmentId::new("assignment-oversight").unwrap(),
            scope_kind: "holding".into(),
            permissions: vec!["organization.manage".into()],
        }
    }

    fn evidence() -> ApprovalEvidence {
        ApprovalEvidence {
            instance: ApprovalEvidenceInstance {
                id: "approval-1".into(),
                company_id: "company-a".into(),
                branch_id: None,
                department_id: None,
                record_type: "expense".into(),
                record_id: "expense-1".into(),
                phase: "request".into(),
                cycle: 1,
                requester_user_id: "requester-a".into(),
                assignee_user_id: Some("assignee-a".into()),
                state: "pending".into(),
                current_step: 0,
                blocked_reason: None,
                version: 2,
                created_at: 100,
                updated_at: 200,
            },
            steps: vec![ApprovalEvidenceStep {
                id: "step-0".into(),
                instance_id: "approval-1".into(),
                ordinal: 0,
                approver_user_id: "approver-a".into(),
                authority: "named".into(),
                state: "pending".into(),
                approver_pool_json: Some("[\"approver-a\",\"approver-b\"]".into()),
                required_role: None,
                stage: None,
                route_snapshot_json: None,
            }],
            history: vec![ApprovalEvidenceDecision {
                id: "decision-1".into(),
                instance_id: "approval-1".into(),
                step_id: None,
                action: "initialize".into(),
                actor_user_id: "actor-a".into(),
                previous_approver_user_id: Some("previous-a".into()),
                approver_user_id: Some("approver-a".into()),
                reason: "Initialize route".into(),
                reviewed_version: 1,
                command_id: "approval:initialize:1".into(),
                created_at: 110,
            }],
            receipts: vec![ApprovalCommandReceipt {
                command_id: "approval:initialize:1".into(),
                operation: "approval.initialize".into(),
                actor_id: "actor-a".into(),
                record_id: "expense-1".into(),
                request_hash: "a".repeat(64),
                result_json: Some("{\"state\":\"pending\"}".into()),
                created_at: 110,
            }],
            audit: vec![ApprovalAuditEvent {
                id: "audit-1".into(),
                command_id: "approval:initialize:1".into(),
                actor_id: "actor-a".into(),
                assignment_id: "assignment-a".into(),
                action: "approval.initialize".into(),
                record_type: "expense_approval".into(),
                record_id: "expense-1".into(),
                record_version: 1,
                purpose: "approval.initialize".into(),
                created_at: 110,
            }],
            outbox: vec![ApprovalOutboxEvent {
                id: "outbox-1".into(),
                command_id: "approval:initialize:1".into(),
                event_type: "approval.initialize".into(),
                aggregate_type: "expense_approval".into(),
                aggregate_id: "expense-1".into(),
                aggregate_version: 1,
                created_at: 110,
            }],
        }
    }

    struct Repo {
        evidence: Option<ApprovalEvidence>,
    }

    impl ApprovalOversightRepository for Repo {
        type Error = BusinessError;

        fn open_queue<'a>(
            &'a mut self,
            _: &'a ApprovalOversightActor,
            _: i64,
        ) -> ApprovalOversightFuture<'a, Vec<ApprovalQueueRow>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn evidence<'a>(
            &'a mut self,
            _: &'a ApprovalOversightActor,
            _: &'a ApprovalEvidenceQuery,
            _: i64,
        ) -> ApprovalOversightFuture<'a, Option<ApprovalEvidence>, Self::Error> {
            Box::pin(async move { Ok(self.evidence.clone()) })
        }
    }

    #[test]
    fn evidence_rejects_mismatched_actor_identity() {
        let query = ApprovalEvidenceQuery::new("expense", "expense-1").unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let mut matched = Repo {
                evidence: Some(evidence()),
            };
            assert!(
                approval_evidence(&mut matched, &actor(), &query, 500)
                    .await
                    .unwrap()
                    .is_some()
            );
            let mut receipt_evidence = evidence();
            receipt_evidence.receipts[0].actor_id = "attacker".into();
            let mut mismatched_receipt = Repo {
                evidence: Some(receipt_evidence),
            };
            assert_eq!(
                approval_evidence(&mut mismatched_receipt, &actor(), &query, 500)
                    .await
                    .unwrap_err()
                    .code,
                "APPROVAL_EVIDENCE_SOURCE_INVALID"
            );
            let mut audit_evidence = evidence();
            audit_evidence.audit[0].actor_id = "attacker".into();
            let mut mismatched_audit = Repo {
                evidence: Some(audit_evidence),
            };
            assert_eq!(
                approval_evidence(&mut mismatched_audit, &actor(), &query, 500)
                    .await
                    .unwrap_err()
                    .code,
                "APPROVAL_EVIDENCE_SOURCE_INVALID"
            );
        });
    }
}
