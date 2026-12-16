//! PostgreSQL executor for the native PMS command ledger.
//!
//! The caller owns one serializable Holding unit. This adapter locks the
//! command key, resolves an exact receipt, writes the workflow-compatible
//! receipt/audit/outbox rows and never opens a transaction or mints authority.
use crate::application::pms_command::{PmsCommandFuture, PmsCommandRepository};
use crate::domain::pms_command::{PmsCommandLedger, conflict, invalid};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

/// Adapter bound to one caller-owned connection for the command ledger.
pub struct PgPmsCommandLedger<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgPmsCommandLedger<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction()
            || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *self.connection)
                .await?
                != "serializable"
        {
            return Err(PersistenceError::new("PMS_COMMAND_UNIT_REQUIRED").into());
        }
        Ok(())
    }

    async fn outbox_payload(command: &PmsCommandLedger) -> Result<String, Error> {
        let authority: serde_json::Value =
            serde_json::from_str(&command.authority_json).unwrap_or(serde_json::Value::Null);
        let mut payload = serde_json::Map::new();
        payload.insert("authority".to_owned(), authority);
        payload.insert(
            "id".to_owned(),
            serde_json::Value::String(command.record_id.clone()),
        );
        if let Some(state) = command.state.as_deref() {
            payload.insert(
                "state".to_owned(),
                serde_json::Value::String(state.to_owned()),
            );
        }
        payload.insert(
            "companyId".to_owned(),
            serde_json::Value::String(command.scope.company_id.clone()),
        );
        if let Some(branch) = command.scope.branch_id.as_deref() {
            payload.insert(
                "branchId".to_owned(),
                serde_json::Value::String(branch.to_owned()),
            );
        }
        if let Some(department) = command.scope.department_id.as_deref() {
            payload.insert(
                "departmentId".to_owned(),
                serde_json::Value::String(department.to_owned()),
            );
        }
        payload.insert(
            "version".to_owned(),
            serde_json::Value::Number(command.version.into()),
        );
        serde_json::to_string(&serde_json::Value::Object(payload)).map_err(|_| invalid().into())
    }
}

impl PmsCommandRepository for PgPmsCommandLedger<'_> {
    type Error = Error;

    fn lock_command<'a>(&'a mut self, key: &'a str) -> PmsCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("pms-command:{key}"))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn request_hash<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PmsCommandFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let stored = sqlx::query_scalar::<_, String>(
                "SELECT request_hash FROM command_receipts WHERE command_id=$1",
            )
            .bind(key)
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(stored)
        })
    }

    fn insert_receipt<'a>(
        &'a mut self,
        command: &'a PmsCommandLedger,
    ) -> PmsCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let stored = sqlx::query_scalar::<_, String>(
                "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id \
                 RETURNING request_hash",
            )
            .bind(&command.key)
            .bind(&command.operation)
            .bind(&command.user_id)
            .bind(&command.request_hash)
            .bind(&command.record_id)
            .bind(&command.result_json)
            .bind(command.now)
            .bind(&command.authority_json)
            .fetch_one(&mut *self.connection)
            .await?;
            if stored != command.request_hash {
                return Err(conflict().into());
            }
            Ok(())
        })
    }

    fn audit<'a>(
        &'a mut self,
        command: &'a PmsCommandLedger,
    ) -> PmsCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,(SELECT authority_json FROM command_receipts WHERE command_id=$2))",
            )
            .bind(command.audit_id())
            .bind(&command.key)
            .bind(&command.user_id)
            .bind(&command.assignment_id)
            .bind(&command.operation)
            .bind(command.record_type())
            .bind(&command.record_id)
            .bind(command.version)
            .bind(command.now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn outbox<'a>(
        &'a mut self,
        command: &'a PmsCommandLedger,
    ) -> PmsCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let payload = Self::outbox_payload(command).await?;
            sqlx::query(
                "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            )
            .bind(command.outbox_id())
            .bind(&command.key)
            .bind(&command.operation)
            .bind(command.record_type())
            .bind(&command.record_id)
            .bind(command.version)
            .bind(payload)
            .bind(command.now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
}

/// Translate a persistence failure into the public business error exposed by
/// the owner route. Composition uses the same mapping for all PMS routes.
pub fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "PMS_COMMAND_UNAVAILABLE",
            "The native hotel command service is unavailable.",
        ),
    }
}
