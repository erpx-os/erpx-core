//! Composition binding for the native handover acknowledgement POST.
//!
//! Workflow owns the receipt/audit/outbox unit, so this module stages the
//! Operations-owned acknowledgement insert in that same serializable unit.
//! The owner handler never writes through a second pool after the ledger
//! command: a failed insert rolls the receipt back with it.
use erpx_operations_server::public::native_r3_handover_ack::AckFuture;
use erpx_operations_server::public::native_r3_handover_ack_write::{
    ACK_INSERT_SQL, ACK_OPERATION, AckCommit, AckCommandLedger, recipient_required,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, IdentifierSource, RecordId,
    TimestampMillis, UserId,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandField, CommandJson, PgCommandAuthority,
    PgCommandLedger, PgOwnerCommandEffects, WorkflowOutput, WorkflowRequest,
};
use serde_json::json;
use sqlx::{Connection, PgConnection};
use std::{collections::BTreeMap, sync::Arc};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_HANDOVER_ACK_WRITE_UNAVAILABLE",
        "The native handover acknowledgement write is unavailable.",
    )
}

fn ledger_error(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => unavailable(),
    }
}

/// One owned Holding writer pool per exact `(company, holding_slug)` target.
#[derive(Clone)]
pub struct PgAckCommandLedger {
    pools: Arc<BTreeMap<(String, String), DatabasePool>>,
}

impl PgAckCommandLedger {
    pub fn new(targets: impl IntoIterator<Item = ((String, String), DatabasePool)>) -> Self {
        Self {
            pools: Arc::new(targets.into_iter().collect()),
        }
    }
}

/// The acknowledgement has no live session authority: the axum ingress has
/// already bound the Company, recipient and version to this exact command.
struct Authority {
    actor: CommandActor,
    request: WorkflowRequest,
}

impl PgCommandAuthority for Authority {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        if !connection.is_in_transaction() {
            return Err(
                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                    "HANDOVER_ACK_TRANSACTION_REQUIRED",
                )
                .into(),
            );
        }
        Ok(())
    }

    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        if request.key != self.request.key
            || request.operation != self.request.operation
            || request.record_id != self.request.record_id
            || request.input != self.request.input
        {
            return Err(BusinessError::invalid(
                "HANDOVER_ACK_REQUEST_CHANGED",
                "Use the exact handover acknowledgement command.",
            )
            .into());
        }
        Ok(self.actor.clone())
    }

    async fn verify_command(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        request: &WorkflowRequest,
        _: CommandDisposition,
    ) -> Result<(), Error> {
        self.authorize(connection, request).await.map(|_| ())
    }
}

/// Owner effects on the ledger's connection. The guard is re-checked inside
/// the same snapshot; the insert carries the handler's exact timestamp.
struct Effects {
    post_id: String,
    user: String,
    version: i64,
    now: i64,
    key: String,
}

impl PgOwnerCommandEffects for Effects {
    async fn lock_sources(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let held: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM social_post_participants WHERE post_id=$1 AND user_id=$2) \
             AND NOT EXISTS(SELECT 1 FROM social_handover_acknowledgements \
             WHERE post_id=$3 AND user_id=$4 AND post_version=$5)",
        )
        .bind(self.post_id.as_str())
        .bind(self.user.as_str())
        .bind(self.post_id.as_str())
        .bind(self.user.as_str())
        .bind(self.version)
        .fetch_one(&mut *connection)
        .await?;
        if !held {
            return Err(recipient_required().into());
        }
        Ok(WorkflowOutput {
            version: self.version,
            result: CommandJson::from_serializable(&json!({
                "postId": self.post_id,
                "postVersion": self.version,
                "acknowledged": true,
            }))?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query(ACK_INSERT_SQL)
            .bind(self.post_id.as_str())
            .bind(self.user.as_str())
            .bind(self.version)
            .bind(self.now)
            .bind(self.key.as_str())
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let command: Option<String> = sqlx::query_scalar(
            "SELECT command_id FROM social_handover_acknowledgements \
             WHERE post_id=$1 AND user_id=$2 AND post_version=$3",
        )
        .bind(self.post_id.as_str())
        .bind(self.user.as_str())
        .bind(self.version)
        .fetch_optional(&mut *connection)
        .await?;
        if command.as_deref() != Some(self.key.as_str()) {
            return Err(unavailable().into());
        }
        Ok(())
    }
}

struct AckClock(i64);

impl Clock for AckClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

struct AckIds;

impl IdentifierSource for AckIds {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID record id")
    }
}

impl AckCommandLedger for PgAckCommandLedger {
    fn commit<'a>(&'a self, command: AckCommit<'a>) -> AckFuture<'a, ()> {
        let pool = self
            .pools
            .get(&(
                command.company.to_owned(),
                command.holding_slug.to_owned(),
            ))
            .cloned();
        let company = command.company.to_owned();
        let user = command.user.to_owned();
        let post_id = command.post_id.to_owned();
        let key = command.key.to_owned();
        let version = command.post_version;
        let now = command.now;
        Box::pin(async move {
            let pool = pool.ok_or_else(unavailable)?;
            let company_id = CompanyId::new(company.clone()).map_err(|_| unavailable())?;
            let actor = CommandActor {
                user_id: UserId::new(user.clone()).map_err(|_| unavailable())?,
                assignment_id: AssignmentId::new(format!("handover-ack-{user}"))
                    .map_err(|_| unavailable())?,
                role: "recipient".into(),
                company_id: company_id.clone(),
                branch_id: CommandField::Null,
                department_id: CommandField::Null,
                authority: CommandField::Null,
                iam: CommandField::Null,
                assignment_scope_kind: "holding".into(),
                assignment_scope_node_id: None,
            };
            let request = WorkflowRequest {
                key: key.clone(),
                operation: ACK_OPERATION.into(),
                record_id: post_id.clone(),
                input: CommandJson::from_serializable(&json!({
                    "postId": post_id,
                    "postVersion": version,
                }))?,
            };
            let mut authority = Authority {
                actor,
                request: request.clone(),
            };
            let mut effects = Effects {
                post_id,
                user,
                version,
                now,
                key,
            };
            let clock = AckClock(now);
            let mut ids = AckIds;
            let mut transaction = pool.raw().begin().await.map_err(|_| unavailable())?;
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *transaction)
                .await
                .map_err(|_| unavailable())?;
            {
                let connection: &mut PgConnection = &mut transaction;
                let mut ledger = PgCommandLedger::new(
                    company_id,
                    connection,
                    &mut authority,
                    &clock,
                    &mut ids,
                );
                ledger.execute(&request, &mut effects).await.map_err(ledger_error)?;
            }
            transaction.commit().await.map_err(|_| unavailable())?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ledger_targets_are_keyed_by_company_and_slug() {
        let ledger = PgAckCommandLedger::new([]);
        assert!(ledger.pools.is_empty());
    }
}
