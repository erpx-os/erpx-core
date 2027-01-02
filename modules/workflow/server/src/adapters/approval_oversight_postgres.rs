//! PostgreSQL adapter for Workflow approval oversight.
//!
//! Reads only Workflow-owned approval evidence (`approval_instances`,
//! `approval_steps`, `approval_decisions`) and the shared, immutable
//! `command_receipts`, `audit_events` and `outbox_events` rows linked from the
//! approval decisions. No business-record, Identity, People or Organization row
//! is read or written. The caller owns the serializable Holding transaction.
use crate::application::approval_oversight::{
    ApprovalOversightFuture, ApprovalOversightRepository,
};
use crate::domain::approval_oversight::{
    ApprovalAuditEvent, ApprovalCommandReceipt, ApprovalEvidence, ApprovalEvidenceDecision,
    ApprovalEvidenceInstance, ApprovalEvidenceQuery, ApprovalEvidenceStep, ApprovalOutboxEvent,
    ApprovalOversightActor, ApprovalQueueRow, MAX_AUDIT, MAX_HISTORY, MAX_OUTBOX, MAX_QUEUE,
    MAX_RECEIPTS, MAX_STEPS, MAX_TEXT, source_invalid,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection, Row};
use std::collections::BTreeSet;

type Error = PgTransactionError<BusinessError>;

macro_rules! scope {
    () => {
        "AND (($4='holding' AND $5::text IS NULL AND $6::text IS NULL) \
         OR ($4='branch' AND branch_id=$5) OR ($4='department' AND department_id=$6)) "
    };
}

const SCOPE: &str = scope!();

const QUEUE: &str = concat!(
    "SELECT id,company_id,branch_id,department_id,record_type,record_id,state,\
 CASE WHEN blocked_reason IS NULL THEN NULL WHEN char_length(blocked_reason)<=$2 THEN blocked_reason END blocked_reason,\
 COALESCE(char_length(blocked_reason),0)>$2 blocked_oversized,version,created_at \
 FROM approval_instances \
 WHERE company_id=$1 ",
    scope!(),
    "AND state IN ('pending','blocked') \
 AND record_type IN ('expense','leave','leave_cancellation','task','overtime') \
 ORDER BY created_at DESC,insertion_order DESC LIMIT $3"
);

const INSTANCE: &str = concat!(
    "SELECT id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,\
 requester_user_id,assignee_user_id,state,current_step,\
 CASE WHEN blocked_reason IS NULL THEN NULL WHEN char_length(blocked_reason)<=$7 THEN blocked_reason END blocked_reason,\
 COALESCE(char_length(blocked_reason),0)>$7 blocked_oversized,version,created_at,updated_at \
 FROM approval_instances \
 WHERE company_id=$1 AND record_type=$2 AND record_id=$3 ",
    scope!(),
    "ORDER BY insertion_order DESC LIMIT 1"
);

const STEPS: &str = "SELECT s.id,s.instance_id,s.ordinal,s.approver_user_id,s.authority,s.state,\
 CASE WHEN s.approver_pool_json IS NULL THEN NULL WHEN char_length(s.approver_pool_json)<=$2 THEN s.approver_pool_json END approver_pool_json,\
 CASE WHEN s.route_snapshot_json IS NULL THEN NULL WHEN char_length(s.route_snapshot_json)<=$2 THEN s.route_snapshot_json END route_snapshot_json,\
 (COALESCE(char_length(s.approver_pool_json),0)>$2 OR COALESCE(char_length(s.route_snapshot_json),0)>$2) oversized,\
 s.required_role,s.stage \
 FROM approval_steps s JOIN approval_instances i ON i.id=s.instance_id \
 WHERE s.instance_id=$1 AND i.company_id=$4 \
 AND (($5='holding' AND $6::text IS NULL AND $7::text IS NULL) \
 OR ($5='branch' AND i.branch_id=$6) OR ($5='department' AND i.department_id=$7)) \
 ORDER BY s.ordinal,s.id LIMIT $3";

const HISTORY: &str = "SELECT d.id,d.instance_id,d.step_id,d.action,d.actor_user_id,d.previous_approver_user_id,\
 d.approver_user_id,\
 CASE WHEN char_length(d.reason)<=$2 THEN d.reason END reason,\
 char_length(d.reason)>$2 oversized,d.reviewed_version,d.command_id,d.created_at \
 FROM approval_decisions d JOIN approval_instances i ON i.id=d.instance_id \
 WHERE d.instance_id=$1 AND i.company_id=$4 \
 AND (($5='holding' AND $6::text IS NULL AND $7::text IS NULL) \
 OR ($5='branch' AND i.branch_id=$6) OR ($5='department' AND i.department_id=$7)) \
 ORDER BY d.created_at,d.insertion_order,d.id LIMIT $3";

const RECEIPTS: &str = "SELECT r.command_id,r.operation,r.actor_id,r.record_id,r.request_hash,\
 CASE WHEN r.result_json IS NULL THEN NULL WHEN char_length(r.result_json)<=$2 THEN r.result_json END result_json,\
 COALESCE(char_length(r.result_json),0)>$2 oversized,r.created_at \
 FROM command_receipts r WHERE r.command_id=ANY($1) \
 AND EXISTS(SELECT 1 FROM approval_decisions d JOIN approval_instances i ON i.id=d.instance_id \
 WHERE d.command_id=r.command_id AND i.company_id=$4 \
 AND (($5='holding' AND $6::text IS NULL AND $7::text IS NULL) \
 OR ($5='branch' AND i.branch_id=$6) OR ($5='department' AND i.department_id=$7))) \
 ORDER BY r.created_at,r.command_id LIMIT $3";

const AUDIT: &str = "SELECT a.id,a.command_id,a.actor_id,a.assignment_id,a.action,a.record_type,a.record_id,\
 a.record_version,a.purpose,a.created_at FROM audit_events a \
 WHERE a.command_id=ANY($1) \
 AND EXISTS(SELECT 1 FROM approval_decisions d JOIN approval_instances i ON i.id=d.instance_id \
 WHERE d.command_id=a.command_id AND i.company_id=$3 \
 AND (($4='holding' AND $5::text IS NULL AND $6::text IS NULL) \
 OR ($4='branch' AND i.branch_id=$5) OR ($4='department' AND i.department_id=$6))) \
 ORDER BY a.created_at,a.id LIMIT $2";

const OUTBOX: &str = "SELECT o.id,o.command_id,o.event_type,o.aggregate_type,o.aggregate_id,\
 o.aggregate_version,o.created_at FROM outbox_events o \
 WHERE o.command_id=ANY($1) \
 AND EXISTS(SELECT 1 FROM approval_decisions d JOIN approval_instances i ON i.id=d.instance_id \
 WHERE d.command_id=o.command_id AND i.company_id=$3 \
 AND (($4='holding' AND $5::text IS NULL AND $6::text IS NULL) \
 OR ($4='branch' AND i.branch_id=$5) OR ($4='department' AND i.department_id=$6))) \
 ORDER BY o.created_at,o.id LIMIT $2";

pub struct PgApprovalOversight<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgApprovalOversight<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("APPROVAL_EVIDENCE_TRANSACTION_REQUIRED").into());
        }
        let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?;
        if isolation != "serializable" {
            return Err(PersistenceError::new("APPROVAL_EVIDENCE_SERIALIZABLE_REQUIRED").into());
        }
        sqlx::query(
            "LOCK TABLE approval_instances,approval_steps,approval_decisions,\
             command_receipts,audit_events,outbox_events IN SHARE MODE",
        )
        .execute(&mut *self.connection)
        .await?;
        Ok(())
    }

    async fn queue_rows(
        &mut self,
        actor: &ApprovalOversightActor,
    ) -> Result<Vec<ApprovalQueueRow>, Error> {
        self.ready().await?;
        let rows = sqlx::query(QUEUE)
            .bind(actor.company_id.as_str())
            .bind(MAX_TEXT as i32)
            .bind(MAX_QUEUE as i64 + 1)
            .bind(actor.scope_kind.as_str())
            .bind(actor.branch_id.as_ref().map(|id| id.as_str()))
            .bind(actor.department_id.as_ref().map(|id| id.as_str()))
            .fetch_all(&mut *self.connection)
            .await?;
        rows.into_iter()
            .map(|row| {
                if row.try_get::<bool, _>("blocked_oversized")? {
                    return Err(source_invalid().into());
                }
                Ok(ApprovalQueueRow {
                    id: row.try_get("id")?,
                    company_id: row.try_get("company_id")?,
                    branch_id: row.try_get("branch_id")?,
                    department_id: row.try_get("department_id")?,
                    record_type: row.try_get("record_type")?,
                    record_id: row.try_get("record_id")?,
                    state: row.try_get("state")?,
                    blocked_reason: row.try_get("blocked_reason")?,
                    version: row.try_get("version")?,
                    created_at: row.try_get("created_at")?,
                })
            })
            .collect()
    }

    async fn instance(
        &mut self,
        actor: &ApprovalOversightActor,
        kind: &str,
        record_id: &str,
    ) -> Result<Option<ApprovalEvidenceInstance>, Error> {
        let row = sqlx::query(INSTANCE)
            .bind(actor.company_id.as_str())
            .bind(kind)
            .bind(record_id)
            .bind(actor.scope_kind.as_str())
            .bind(actor.branch_id.as_ref().map(|id| id.as_str()))
            .bind(actor.department_id.as_ref().map(|id| id.as_str()))
            .bind(MAX_TEXT as i32)
            .fetch_optional(&mut *self.connection)
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        if row.try_get::<bool, _>("blocked_oversized")? {
            return Err(source_invalid().into());
        }
        Ok(Some(ApprovalEvidenceInstance {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            record_type: row.try_get("record_type")?,
            record_id: row.try_get("record_id")?,
            phase: row.try_get("phase")?,
            cycle: row.try_get("cycle")?,
            requester_user_id: row.try_get("requester_user_id")?,
            assignee_user_id: row.try_get("assignee_user_id")?,
            state: row.try_get("state")?,
            current_step: row.try_get("current_step")?,
            blocked_reason: row.try_get("blocked_reason")?,
            version: row.try_get("version")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        }))
    }

    async fn steps(
        &mut self,
        actor: &ApprovalOversightActor,
        instance_id: &str,
    ) -> Result<Vec<ApprovalEvidenceStep>, Error> {
        let rows = sqlx::query(STEPS)
            .bind(instance_id)
            .bind(MAX_TEXT as i32)
            .bind(MAX_STEPS as i64 + 1)
            .bind(actor.company_id.as_str())
            .bind(actor.scope_kind.as_str())
            .bind(actor.branch_id.as_ref().map(|id| id.as_str()))
            .bind(actor.department_id.as_ref().map(|id| id.as_str()))
            .fetch_all(&mut *self.connection)
            .await?;
        rows.into_iter()
            .map(|row| {
                if row.try_get::<bool, _>("oversized")? {
                    return Err(source_invalid().into());
                }
                Ok(ApprovalEvidenceStep {
                    id: row.try_get("id")?,
                    instance_id: row.try_get("instance_id")?,
                    ordinal: row.try_get("ordinal")?,
                    approver_user_id: row.try_get("approver_user_id")?,
                    authority: row.try_get("authority")?,
                    state: row.try_get("state")?,
                    approver_pool_json: row.try_get("approver_pool_json")?,
                    required_role: row.try_get("required_role")?,
                    stage: row.try_get("stage")?,
                    route_snapshot_json: row.try_get("route_snapshot_json")?,
                })
            })
            .collect()
    }

    async fn history(
        &mut self,
        actor: &ApprovalOversightActor,
        instance_id: &str,
    ) -> Result<Vec<ApprovalEvidenceDecision>, Error> {
        let rows = sqlx::query(HISTORY)
            .bind(instance_id)
            .bind(MAX_TEXT as i32)
            .bind(MAX_HISTORY as i64 + 1)
            .bind(actor.company_id.as_str())
            .bind(actor.scope_kind.as_str())
            .bind(actor.branch_id.as_ref().map(|id| id.as_str()))
            .bind(actor.department_id.as_ref().map(|id| id.as_str()))
            .fetch_all(&mut *self.connection)
            .await?;
        rows.into_iter()
            .map(|row| {
                if row.try_get::<bool, _>("oversized")? {
                    return Err(source_invalid().into());
                }
                Ok(ApprovalEvidenceDecision {
                    id: row.try_get("id")?,
                    instance_id: row.try_get("instance_id")?,
                    step_id: row.try_get("step_id")?,
                    action: row.try_get("action")?,
                    actor_user_id: row.try_get("actor_user_id")?,
                    previous_approver_user_id: row.try_get("previous_approver_user_id")?,
                    approver_user_id: row.try_get("approver_user_id")?,
                    reason: row.try_get("reason")?,
                    reviewed_version: row.try_get("reviewed_version")?,
                    command_id: row.try_get("command_id")?,
                    created_at: row.try_get("created_at")?,
                })
            })
            .collect()
    }

    async fn receipts(
        &mut self,
        actor: &ApprovalOversightActor,
        ids: &[String],
    ) -> Result<Vec<ApprovalCommandReceipt>, Error> {
        let rows = sqlx::query(RECEIPTS)
            .bind(ids)
            .bind(MAX_TEXT as i32)
            .bind(MAX_RECEIPTS as i64 + 1)
            .bind(actor.company_id.as_str())
            .bind(actor.scope_kind.as_str())
            .bind(actor.branch_id.as_ref().map(|id| id.as_str()))
            .bind(actor.department_id.as_ref().map(|id| id.as_str()))
            .fetch_all(&mut *self.connection)
            .await?;
        rows.into_iter()
            .map(|row| {
                if row.try_get::<bool, _>("oversized")? {
                    return Err(source_invalid().into());
                }
                Ok(ApprovalCommandReceipt {
                    command_id: row.try_get("command_id")?,
                    operation: row.try_get("operation")?,
                    actor_id: row.try_get("actor_id")?,
                    record_id: row.try_get("record_id")?,
                    request_hash: row.try_get("request_hash")?,
                    result_json: row.try_get("result_json")?,
                    created_at: row.try_get("created_at")?,
                })
            })
            .collect()
    }

    async fn audit(
        &mut self,
        actor: &ApprovalOversightActor,
        ids: &[String],
    ) -> Result<Vec<ApprovalAuditEvent>, Error> {
        let rows = sqlx::query(AUDIT)
            .bind(ids)
            .bind(MAX_AUDIT as i64 + 1)
            .bind(actor.company_id.as_str())
            .bind(actor.scope_kind.as_str())
            .bind(actor.branch_id.as_ref().map(|id| id.as_str()))
            .bind(actor.department_id.as_ref().map(|id| id.as_str()))
            .fetch_all(&mut *self.connection)
            .await?;
        rows.into_iter()
            .map(|row| {
                Ok(ApprovalAuditEvent {
                    id: row.try_get("id")?,
                    command_id: row.try_get("command_id")?,
                    actor_id: row.try_get("actor_id")?,
                    assignment_id: row.try_get("assignment_id")?,
                    action: row.try_get("action")?,
                    record_type: row.try_get("record_type")?,
                    record_id: row.try_get("record_id")?,
                    record_version: row.try_get("record_version")?,
                    purpose: row.try_get("purpose")?,
                    created_at: row.try_get("created_at")?,
                })
            })
            .collect()
    }

    async fn outbox(
        &mut self,
        actor: &ApprovalOversightActor,
        ids: &[String],
    ) -> Result<Vec<ApprovalOutboxEvent>, Error> {
        let rows = sqlx::query(OUTBOX)
            .bind(ids)
            .bind(MAX_OUTBOX as i64 + 1)
            .bind(actor.company_id.as_str())
            .bind(actor.scope_kind.as_str())
            .bind(actor.branch_id.as_ref().map(|id| id.as_str()))
            .bind(actor.department_id.as_ref().map(|id| id.as_str()))
            .fetch_all(&mut *self.connection)
            .await?;
        rows.into_iter()
            .map(|row| {
                Ok(ApprovalOutboxEvent {
                    id: row.try_get("id")?,
                    command_id: row.try_get("command_id")?,
                    event_type: row.try_get("event_type")?,
                    aggregate_type: row.try_get("aggregate_type")?,
                    aggregate_id: row.try_get("aggregate_id")?,
                    aggregate_version: row.try_get("aggregate_version")?,
                    created_at: row.try_get("created_at")?,
                })
            })
            .collect()
    }
}

impl ApprovalOversightRepository for PgApprovalOversight<'_> {
    type Error = Error;

    fn open_queue<'a>(
        &'a mut self,
        actor: &'a ApprovalOversightActor,
        _: i64,
    ) -> ApprovalOversightFuture<'a, Vec<ApprovalQueueRow>, Self::Error> {
        Box::pin(async move { self.queue_rows(actor).await })
    }

    fn evidence<'a>(
        &'a mut self,
        actor: &'a ApprovalOversightActor,
        query: &'a ApprovalEvidenceQuery,
        _: i64,
    ) -> ApprovalOversightFuture<'a, Option<ApprovalEvidence>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let Some(instance) = self
                .instance(actor, query.kind.as_str(), query.record_id.as_str())
                .await?
            else {
                return Ok(None);
            };
            let steps = self.steps(actor, instance.id.as_str()).await?;
            if steps.len() > MAX_STEPS {
                return Err(source_invalid().into());
            }
            let history = self.history(actor, instance.id.as_str()).await?;
            if history.len() > MAX_HISTORY {
                return Err(source_invalid().into());
            }
            let command_ids = history
                .iter()
                .map(|decision| decision.command_id.clone())
                .collect::<BTreeSet<_>>();
            if command_ids.len() > MAX_RECEIPTS {
                return Err(source_invalid().into());
            }
            let ids = command_ids.into_iter().collect::<Vec<_>>();
            let (receipts, audit, outbox) = if ids.is_empty() {
                (Vec::new(), Vec::new(), Vec::new())
            } else {
                (
                    self.receipts(actor, &ids).await?,
                    self.audit(actor, &ids).await?,
                    self.outbox(actor, &ids).await?,
                )
            };
            if receipts.len() > MAX_RECEIPTS || audit.len() > MAX_AUDIT || outbox.len() > MAX_OUTBOX
            {
                return Err(source_invalid().into());
            }
            Ok(Some(ApprovalEvidence {
                instance,
                steps,
                history,
                receipts,
                audit,
                outbox,
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_and_instance_filter_company_scope_before_limit() {
        for sql in [QUEUE, INSTANCE] {
            assert!(sql.contains("company_id=$1"), "{sql}");
            assert!(sql.contains(SCOPE), "{sql}");
            assert!(sql.contains("$4='holding'"), "{sql}");
            assert!(sql.contains("$4='branch' AND branch_id=$5"), "{sql}");
            assert!(
                sql.contains("$4='department' AND department_id=$6"),
                "{sql}"
            );
        }
        assert!(
            QUEUE.find(SCOPE).unwrap() < QUEUE.find("LIMIT $3").unwrap(),
            "{QUEUE}"
        );
        assert!(
            INSTANCE.contains("char_length(blocked_reason)<=$7"),
            "{INSTANCE}"
        );
    }

    #[test]
    fn evidence_queries_filter_company_scope_before_limit() {
        for sql in [STEPS, HISTORY, RECEIPTS, AUDIT, OUTBOX] {
            assert!(sql.contains("company_id="), "{sql}");
            assert!(sql.contains("='holding'"), "{sql}");
            assert!(sql.contains("='branch' AND i.branch_id="), "{sql}");
            assert!(sql.contains("='department' AND i.department_id="), "{sql}");
            assert!(sql.contains("JOIN approval_instances i"), "{sql}");
            assert!(
                sql.find("='holding'").unwrap() < sql.find("LIMIT").unwrap(),
                "{sql}"
            );
        }
        assert!(STEPS.contains("i.company_id=$4"), "{STEPS}");
        assert!(HISTORY.contains("i.company_id=$4"), "{HISTORY}");
        assert!(RECEIPTS.contains("i.company_id=$4"), "{RECEIPTS}");
        assert!(AUDIT.contains("i.company_id=$3"), "{AUDIT}");
        assert!(OUTBOX.contains("i.company_id=$3"), "{OUTBOX}");
        for sql in [RECEIPTS, AUDIT, OUTBOX] {
            assert!(
                sql.contains("EXISTS(SELECT 1 FROM approval_decisions d"),
                "{sql}"
            );
        }
    }
}
