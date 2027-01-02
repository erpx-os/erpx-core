//! PostgreSQL adapter for native PMS cutover-import writes.
//!
//! The caller owns one serializable Holding transaction and fresh
//! Account/IAM authority. This adapter writes only pms-owned import batch,
//! balance, document and property facts plus the standard command
//! receipt/audit/outbox ledger. All Finance opening facts, workflow receipts
//! and PMS snapshot rows stay with their own owners/consumers.
use crate::adapters::property_cutover_postgres::PgPmsPropertyCutover;
use crate::application::pms_import::{
    AppliedWrite, ApproveWrite, BalanceWrite, BatchFacts, DocumentWrite, ImportLedgerEntry,
    PartyWrite, PaymentWrite, PersistRecordsWrite, PmsImportActor, PmsImportCommandFuture,
    PmsImportCommandRepository, PreviewWrite, PropertyWrite, StoredImportReceipt,
};
use crate::domain::pms_import::{BatchState, idempotency_conflict, invalid};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn write_error(error: sqlx::Error) -> Error {
    if error
        .as_database_error()
        .and_then(|value| value.code())
        .as_deref()
        == Some("23505")
    {
        conflict(
            "CONFLICT",
            "The import record changed, a reference is unavailable, or this value already exists. Refresh and review again.",
        )
        .into()
    } else {
        error.into()
    }
}

pub trait PmsImportFinanceOpeningPort: Send {
    fn ensure_opening_party<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        command: &'a PartyWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Error>;
    fn create_opening_payment<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        command: &'a PaymentWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Error>;
}

const RECEIPT_SQL: &str = "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND actor_id=$2 AND authority_json::jsonb->>'companyId'=$3";
const PARTY_SQL: &str = "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,created_at,updated_at) VALUES($1,$2,'customer',$3,$4,'THB','active',$5,$6) ON CONFLICT(id) DO NOTHING";
const PAYMENT_SQL: &str = "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,status,journal_id,created_by,approved_by,created_at,updated_at) VALUES($1,$2,$3,'receipt',$4,$5,'THB',$6,0,'settled',$7,$8,$9,$10,$11)";

pub struct PgFinancePmsOpeningPort;

impl PmsImportFinanceOpeningPort for PgFinancePmsOpeningPort {
    fn ensure_opening_party<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        command: &'a PartyWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Error> {
        Box::pin(async move {
            sqlx::query(PARTY_SQL)
                .bind(command.party_id)
                .bind(command.company_id)
                .bind(command.code)
                .bind(command.name)
                .bind(command.now)
                .bind(command.now2)
                .execute(&mut *connection)
                .await
                .map_err(write_error)?;
            Ok(())
        })
    }

    fn create_opening_payment<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        command: &'a PaymentWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Error> {
        Box::pin(async move {
            sqlx::query(PAYMENT_SQL)
                .bind(command.payment_id)
                .bind(command.company_id)
                .bind(command.party_id)
                .bind(command.payment_number)
                .bind(command.cutover_date)
                .bind(command.total)
                .bind(command.journal_id)
                .bind(command.created_by)
                .bind(command.approved_by)
                .bind(command.now)
                .bind(command.now2)
                .execute(&mut *connection)
                .await
                .map_err(write_error)?;
            Ok(())
        })
    }
}

pub struct PgPmsImportCommand<'c> {
    connection: &'c mut PgConnection,
    company: CompanyId,
    user_id: String,
    assignment_id: String,
    authority_json: String,
    finance: Option<Box<dyn PmsImportFinanceOpeningPort>>,
}

impl<'c> PgPmsImportCommand<'c> {
    fn base(connection: &'c mut PgConnection, actor: &PmsImportActor) -> Self {
        Self {
            connection,
            company: CompanyId::new(&actor.company_id).expect("validated company"),
            user_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            authority_json: actor.authority_json.clone(),
            finance: None,
        }
    }

    pub fn new(connection: &'c mut PgConnection, actor: &PmsImportActor) -> Self {
        Self::new_legacy_migration(connection, actor)
    }

    pub fn new_legacy_migration(connection: &'c mut PgConnection, actor: &PmsImportActor) -> Self {
        Self::base(connection, actor)
    }

    pub fn new_with_finance_opening_port<P: PmsImportFinanceOpeningPort + 'static>(
        connection: &'c mut PgConnection,
        actor: &PmsImportActor,
        port: P,
    ) -> Self {
        let mut command = Self::base(connection, actor);
        command.finance = Some(Box::new(port));
        command
    }

    async fn read_ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("PMS_IMPORT_TRANSACTION_REQUIRED").into());
        }
        Ok(())
    }

    async fn ready(&mut self) -> Result<(), Error> {
        self.read_ready().await?;
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(PersistenceError::new("PMS_IMPORT_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    async fn insert_ledger(&mut self, entry: &ImportLedgerEntry<'_>) -> Result<(), Error> {
        let result = serde_json::to_string(entry.result).map_err(|_| invalid())?;
        let changed = sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
             result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
             ON CONFLICT(command_id) DO NOTHING",
        )
        .bind(entry.key)
        .bind(entry.operation)
        .bind(&self.user_id)
        .bind(entry.request_hash)
        .bind(entry.record_id)
        .bind(result)
        .bind(entry.now)
        .bind(&self.authority_json)
        .execute(&mut *self.connection)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(idempotency_conflict().into());
        }
        sqlx::query(
            "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,\
             record_id,record_version,purpose,created_at,authority_json) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10) ON CONFLICT(id) DO NOTHING",
        )
        .bind(format!("pms-import-audit-{}", entry.key))
        .bind(entry.key)
        .bind(&self.user_id)
        .bind(&self.assignment_id)
        .bind(entry.operation)
        .bind(entry.record_type)
        .bind(entry.record_id)
        .bind(entry.version)
        .bind(entry.now)
        .bind(&self.authority_json)
        .execute(&mut *self.connection)
        .await?;
        let authority: Value = serde_json::from_str(&self.authority_json).unwrap_or(Value::Null);
        let payload = serde_json::json!({
            "authority": authority,
            "id": entry.record_id,
            "state": entry.state,
            "companyId": self.company.as_str(),
            "version": entry.version,
        })
        .to_string();
        sqlx::query(
            "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
             aggregate_version,payload_json,created_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
        )
        .bind(format!("pms-import-outbox-{}", entry.key))
        .bind(entry.key)
        .bind(entry.operation)
        .bind(entry.record_type)
        .bind(entry.record_id)
        .bind(entry.version)
        .bind(payload)
        .bind(entry.now)
        .execute(&mut *self.connection)
        .await?;
        Ok(())
    }
}

impl PmsImportCommandRepository for PgPmsImportCommand<'_> {
    type Error = Error;

    fn connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut *self.connection)
    }

    fn lock_command<'a>(&'a mut self, key: &'a str) -> PmsImportCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("pms-import-command:{key}"))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn request_hash<'a>(
        &'a mut self,
        identity: &'a str,
    ) -> PmsImportCommandFuture<'a, String, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Ok(
                sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
                    .bind(identity)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PmsImportCommandFuture<'a, Option<StoredImportReceipt>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(RECEIPT_SQL)
                .bind(key)
                .bind(&self.user_id)
                .bind(self.company.as_str())
                .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else {
                return Ok(None);
            };
            let request_hash = row.try_get::<String, _>("request_hash")?;
            let result = match row.try_get::<Option<String>, _>("result_json")? {
                None => None,
                Some(value) => Some(serde_json::from_str(&value).map_err(|_| {
                    Error::Business(BusinessError::new(
                        FailureKind::Unavailable,
                        "PMS_IMPORT_RECEIPT_INVALID",
                        "The import command receipt is invalid.",
                    ))
                })?),
            };
            Ok(Some(StoredImportReceipt {
                request_hash,
                result,
            }))
        })
    }

    fn ledger<'a>(
        &'a mut self,
        entry: &'a ImportLedgerEntry<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            self.insert_ledger(entry).await
        })
    }

    fn batch<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> PmsImportCommandFuture<'a, Option<BatchFacts>, Self::Error> {
        Box::pin(async move {
            self.read_ready().await?;
            let row = sqlx::query(
                "SELECT state,version,property_id,cutover_date,property_version,definition_json,\
                 created_by,approved_by,opening_journal_id \
                 FROM pms_import_batches WHERE id=$1 AND company_id=$2",
            )
            .bind(id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else {
                return Ok(None);
            };
            let state = BatchState::parse(&row.try_get::<String, _>("state")?)?;
            // `version` and `property_version` are INTEGER columns.
            let version = i64::from(row.try_get::<i32, _>("version")?);
            let property_id = row.try_get::<String, _>("property_id")?;
            let cutover_date = row.try_get::<String, _>("cutover_date")?;
            let expected_version = i64::from(row.try_get::<i32, _>("property_version")?);
            let definition_json = row.try_get::<String, _>("definition_json")?;
            let created_by = row.try_get::<String, _>("created_by")?;
            let approved_by = row.try_get::<Option<String>, _>("approved_by")?;
            let opening_journal_id = row.try_get::<Option<String>, _>("opening_journal_id")?;
            Ok(Some(BatchFacts {
                state,
                version,
                property_id,
                expected_version,
                cutover_date,
                definition_json,
                created_by,
                approved_by,
                opening_journal_id,
            }))
        })
    }

    fn check_property_cutover<'a>(
        &'a mut self,
        company: &'a str,
        property_id: &'a str,
        expected_version: i64,
        cutover_date: &'a str,
    ) -> PmsImportCommandFuture<'a, crate::domain::property_cutover::CutoverFacts, Self::Error>
    {
        Box::pin(async move {
            self.read_ready().await?;
            // The merged property-cutover port on this command's own
            // connection/unit; its read reuses the room-board property row.
            // The command consumes the gated facts (pricing included) the
            // import simulation prices with.
            let mut cutover = PgPmsPropertyCutover::new(&mut *self.connection);
            crate::application::property_cutover::check_property_cutover(
                company,
                property_id,
                expected_version,
                cutover_date,
                &mut cutover,
            )
            .await
        })
    }

    fn snapshot_records<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsImportCommandFuture<'a, Vec<crate::domain::room_board::PmsRecord>, Self::Error> {
        Box::pin(async move {
            self.read_ready().await?;
            // The room-board owner read on this command's own connection:
            // its existing bounded kind read loads exactly the kinds the
            // simulation planners inspect, so no new statement is added.
            crate::adapters::room_board::import_snapshot_records(&mut *self.connection, property_id)
                .await
        })
    }

    fn same_person<'a>(
        &'a mut self,
        actor_user: &'a str,
        other_user: &'a str,
        company: &'a str,
    ) -> PmsImportCommandFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.read_ready().await?;
            // The existing IAM person-alias probe (0020_iam.sql):
            // `a = b` or both users share an `iam_members.person_id` in the
            // Company. Same probe PMS read SQL already runs in this crate.
            Ok(
                sqlx::query_scalar::<_, bool>("SELECT iam_same_person($1,$2,$3)")
                    .bind(actor_user)
                    .bind(other_user)
                    .bind(company)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn preview<'a>(
        &'a mut self,
        command: &'a PreviewWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO pms_import_batches(id,company_id,property_id,cutover_date,\
                 property_version,definition_json,report_json,created_by,created_at,updated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
            )
            .bind(command.batch_id)
            .bind(command.company_id)
            .bind(command.property_id)
            .bind(command.cutover_date)
            .bind(command.expected_version)
            .bind(command.definition_json)
            .bind(command.report_json)
            .bind(command.user_id)
            .bind(command.now)
            .bind(command.now2)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?;
            Ok(())
        })
    }

    fn approve<'a>(
        &'a mut self,
        command: &'a ApproveWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "UPDATE pms_import_batches SET state='approved',approved_by=$2,\
                 opening_journal_id=$3,version=$4,updated_at=$5 \
                 WHERE id=$1 AND state='preview'",
            )
            .bind(command.id)
            .bind(command.user_id)
            .bind(command.opening_journal_id)
            .bind(command.version)
            .bind(command.now)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?
            .rows_affected();
            if changed != 1 {
                return Err(conflict(
                    "PMS_IMPORT_STATE",
                    "The import batch changed. Refresh it before approving.",
                )
                .into());
            }
            Ok(())
        })
    }

    fn balance<'a>(
        &'a mut self,
        command: &'a BalanceWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let pocket = match command.pocket {
                crate::domain::pms_import::ImportPocket::Advance => "advance",
                crate::domain::pms_import::ImportPocket::Deposit => "deposit",
                crate::domain::pms_import::ImportPocket::Due => "due",
            };
            sqlx::query(
                "INSERT INTO pms_import_balances(batch_id,source_key,property_id,\
                 guest_account_id,entry_id,pocket,amount_minor,finance_payment_id,finance_invoice_id) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            )
            .bind(command.id)
            .bind(command.source_key)
            .bind(command.property_id)
            .bind(command.guest_account_id)
            .bind(command.entry_id)
            .bind(pocket)
            .bind(command.total)
            .bind(command.payment_id)
            .bind(command.invoice_id)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?;
            Ok(())
        })
    }

    fn document<'a>(
        &'a mut self,
        command: &'a DocumentWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO pms_documents(id,property_id,guest_account_id,kind,\
                 finance_id,snapshot_json,created_at) VALUES($1,$2,$3,'opening',$4,$5,$6)",
            )
            .bind(command.id)
            .bind(command.property_id)
            .bind(command.guest_account_id)
            .bind(command.finance_id)
            .bind(command.snapshot_json)
            .bind(command.now)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?;
            Ok(())
        })
    }

    fn property<'a>(
        &'a mut self,
        command: &'a PropertyWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pms_properties SET version=version+1,updated_at=$2 WHERE id=$1")
                .bind(command.property_id)
                .bind(command.now)
                .execute(&mut *self.connection)
                .await
                .map_err(write_error)?;
            Ok(())
        })
    }

    fn applied<'a>(
        &'a mut self,
        command: &'a AppliedWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "UPDATE pms_import_batches SET state='applied',version=$2,updated_at=$3 \
                 WHERE id=$1 AND state='approved'",
            )
            .bind(command.id)
            .bind(command.version)
            .bind(command.now)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?
            .rows_affected();
            if changed != 1 {
                return Err(conflict(
                    "PMS_IMPORT_STATE",
                    "The import batch changed. Refresh it before applying.",
                )
                .into());
            }
            Ok(())
        })
    }

    fn write_context<'a>(&'a mut self) -> PmsImportCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            // The retained owner write-context guard, executed from its
            // merged native read plan (`PMS_RD_WRITE_CONTEXT`:
            // `SELECT set_config('erpx.pms_write','on',true)`) on this
            // command's own unit — the same statement `tx.writeContext({})`
            // ran in the TS flow before its mutations.
            let statement = crate::adapters::native_read_sql::read_statement(
                crate::adapters::native_read_sql::PMS_RD_WRITE_CONTEXT,
            )
            .expect("write-context read plan");
            sqlx::query(sqlx::AssertSqlSafe(statement.sql))
                .execute(&mut *self.connection)
                .await
                .map_err(write_error)?;
            Ok(())
        })
    }

    fn persist_records<'a>(
        &'a mut self,
        command: &'a PersistRecordsWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            // The retained `persistPmsRecords` batch: changed records in
            // snapshot order, 500 per statement, upserted through the
            // existing `pms_w097` owner-write plan with the exact TS fact
            // shape `{id, id2: propertyId, kind, fact3: dataJson, version,
            // updatedAt}`. No new statement is introduced.
            for chunk in command.records.chunks(500) {
                let facts: Vec<Value> = chunk
                    .iter()
                    .map(|record| {
                        serde_json::json!({
                            "id": record.id,
                            "id2": command.property_id,
                            "kind": record.kind,
                            "fact3": serde_json::to_string(&record.data).unwrap_or_default(),
                            "version": record.version,
                            "updatedAt": record.updated_at,
                        })
                    })
                    .collect();
                let payload = serde_json::to_string(&facts).map_err(|_| invalid())?;
                let statement = crate::domain::pms_owner_write::statement(
                    "pms_w097",
                    vec![Value::String(payload)],
                )
                .map_err(Error::from)?;
                // Same `?` -> `$n` positional conversion the owner-write
                // executor applies to its planned statements.
                let mut sql = String::with_capacity(statement.sql.len() + 4);
                let mut ordinal = 0usize;
                for ch in statement.sql.chars() {
                    if ch == '?' {
                        ordinal += 1;
                        sql.push('$');
                        sql.push_str(&ordinal.to_string());
                    } else {
                        sql.push(ch);
                    }
                }
                let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
                for value in &statement.values {
                    query = match value {
                        Value::String(text) => query.bind(text.clone()),
                        other => query.bind(other.to_string()),
                    };
                }
                query
                    .execute(&mut *self.connection)
                    .await
                    .map_err(write_error)?;
            }
            Ok(())
        })
    }

    fn party<'a>(
        &'a mut self,
        command: &'a PartyWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let PgPmsImportCommand {
                connection, finance, ..
            } = &mut *self;
            if let Some(port) = finance.as_mut() {
                return port.ensure_opening_party(&mut **connection, command).await;
            }
            let mut port = PgFinancePmsOpeningPort;
            port.ensure_opening_party(&mut **connection, command).await
        })
    }

    fn payment<'a>(
        &'a mut self,
        command: &'a PaymentWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let PgPmsImportCommand {
                connection, finance, ..
            } = &mut *self;
            if let Some(port) = finance.as_mut() {
                return port.create_opening_payment(&mut **connection, command).await;
            }
            let mut port = PgFinancePmsOpeningPort;
            port.create_opening_payment(&mut **connection, command).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordinals(sql: &str) -> Vec<usize> {
        let mut values = Vec::new();
        let mut chars = sql.chars();
        while let Some(ch) = chars.next() {
            if ch == '$' {
                let digits: String = chars.by_ref().take_while(|ch| ch.is_ascii_digit()).collect();
                if let Ok(value) = digits.parse() {
                    values.push(value);
                }
            }
        }
        values
    }

    #[test]
    fn opening_sql_matches_finance_statements() {
        assert_eq!(
            PARTY_SQL,
            "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,created_at,updated_at) VALUES($1,$2,'customer',$3,$4,'THB','active',$5,$6) ON CONFLICT(id) DO NOTHING"
        );
        assert_eq!(
            PAYMENT_SQL,
            "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,status,journal_id,created_by,approved_by,created_at,updated_at) VALUES($1,$2,$3,'receipt',$4,$5,'THB',$6,0,'settled',$7,$8,$9,$10,$11)"
        );
    }

    #[test]
    fn receipt_sql_binds_actor_and_tenant() {
        assert_eq!(
            RECEIPT_SQL,
            "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND actor_id=$2 AND authority_json::jsonb->>'companyId'=$3"
        );
        assert_eq!(ordinals(RECEIPT_SQL), vec![1, 2, 3]);
    }

    #[test]
    fn opening_sql_placeholders_are_sequential() {
        assert_eq!(ordinals(PARTY_SQL), vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(ordinals(PAYMENT_SQL), (1..=11).collect::<Vec<_>>());
    }

    #[test]
    fn finance_opening_port_implements_trait() {
        fn assert_port<P: PmsImportFinanceOpeningPort>(_: &P) {}
        assert_port(&PgFinancePmsOpeningPort);
        let _: Box<dyn PmsImportFinanceOpeningPort> = Box::new(PgFinancePmsOpeningPort);
    }
}
