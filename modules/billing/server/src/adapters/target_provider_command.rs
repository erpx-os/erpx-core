//! PostgreSQL adapter for the native Billing target provider evidence commands.
//! SQL is Billing-owned Control SQL; caller owns the serializable transaction.
use crate::application::BillingFuture;
use crate::application::cost::{AccountSnapshot, AuditEntry, ReceiptSnapshot};
use crate::application::target_provider_command::TargetProviderRepository;
use crate::domain::actor::BillingActor;
use crate::domain::target_provider_command::{
    ProviderMeter, ValidatedProviderCost, ValidatedStatement,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const DIGEST_SQL: &str = "SELECT encode(sha256(convert_to($1,'UTF8')),'hex')";
const LOCK_SQL: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";
const RECEIPT_SQL: &str = "SELECT digest,result_json FROM billing_receipts WHERE id=$1";
const HOLDING_EXISTS_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM holding_bindings WHERE holding_id=$1)";
const ACCOUNT_SQL: &str =
    "SELECT version FROM billing_accounts WHERE holding_id=$1 FOR UPDATE";
const METER_SQL: &str = "SELECT provider,cost_status,cost_reconciled_at::text cost_reconciled_at,\
     verified_cost_satang::text verified_cost_satang FROM billing_usage_meters \
     WHERE holding_id=$1 AND month=$2 AND source_key=$3 \
     AND meter_kind='ai' AND funding_source='erpx' AND request_status='succeeded'";
const EVIDENCE_SQL: &str = "SELECT EXISTS(SELECT 1 FROM billing_evidence \
     WHERE id=$1 AND holding_id=$2 AND source_state='available')";
const APPROVED_SQL: &str = "SELECT EXISTS(SELECT 1 FROM billing_target_rated_periods \
     WHERE holding_id=$1 AND month=$2 AND state='approved')";
const EXISTING_COST_SQL: &str = "SELECT EXISTS(SELECT 1 FROM billing_target_provider_costs \
     WHERE holding_id=$1 AND month=$2 AND source_key=$3)";
const INSERT_COST_SQL: &str = "INSERT INTO billing_target_provider_costs\
     (holding_id,month,source_key,provider,statement_id,original_currency,\
      original_minor,fx_numerator,fx_denominator,provider_cost_satang,evidence_id,\
      verified_by,verified_at) \
     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) \
     ON CONFLICT DO NOTHING RETURNING holding_id";
const STATEMENT_TOTAL_SQL: &str = "SELECT COUNT(*)::bigint,COALESCE(SUM(original_minor),0)::text \
     FROM billing_target_provider_costs WHERE holding_id=$1 AND month=$2 \
     AND provider=$3 AND statement_id=$4 AND original_currency=$5";
const INSERT_STATEMENT_SQL: &str = "INSERT INTO billing_target_statements\
     (holding_id,month,provider,statement_id,evidence_id,provider_total_minor,\
      original_currency,reconciled_total_minor,verified_by,verified_at) \
     VALUES($1,$2,$3,$4,$5,$6,$7,$6,$8,$9) \
     ON CONFLICT DO NOTHING RETURNING holding_id";
const INCREMENT_SQL: &str = "UPDATE billing_accounts SET version=version+1 \
     WHERE holding_id=$1 AND version=$2 RETURNING version";
const INSERT_AUDIT_SQL: &str = "INSERT INTO billing_audit(id,holding_id,actor,action,reason,details_json,created_at) \
     VALUES($1,$2,$3,$4,$5,$6,$7)";
const INSERT_RECEIPT_SQL: &str = "INSERT INTO billing_receipts(id,digest,result_json,created_at) \
     VALUES($1,$2,$3,$4) ON CONFLICT(id) DO NOTHING";

async fn serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("BILLING_COMMAND_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("BILLING_COMMAND_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

pub struct PgTargetProviderRepository<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgTargetProviderRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

impl TargetProviderRepository for PgTargetProviderRepository<'_> {
    type Error = Error;

    fn digest<'a>(&'a mut self, value: &'a str) -> BillingFuture<'a, String, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(
                sqlx::query_scalar(DIGEST_SQL)
                    .bind(value)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn lock_holding<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query(LOCK_SQL)
                .bind(format!("billing:{}", holding.as_str()))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn lock_command<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query(LOCK_SQL)
                .bind(format!("billing-command:{key}"))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(RECEIPT_SQL)
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| {
                Ok::<_, Error>(ReceiptSnapshot {
                    digest: row.try_get("digest")?,
                    result_json: row.try_get("result_json")?,
                })
            })
            .transpose()
        })
    }

    fn holding_exists<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar::<_, bool>(HOLDING_EXISTS_SQL)
            .bind(holding.as_str())
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn account_for_update<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<AccountSnapshot>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row =
                sqlx::query(ACCOUNT_SQL)
                    .bind(holding.as_str())
                    .fetch_optional(&mut *self.connection)
                    .await?;
            row.map(|row| {
                Ok::<_, Error>(AccountSnapshot {
                    version: i64::from(row.try_get::<i32, _>("version")?),
                })
            })
            .transpose()
        })
    }

    fn successful_platform_meter<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
        source_key: &'a str,
    ) -> BillingFuture<'a, Option<ProviderMeter>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(METER_SQL)
            .bind(holding.as_str())
            .bind(month)
            .bind(source_key)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok(ProviderMeter {
                    provider: row.try_get("provider")?,
                    cost_status: row.try_get("cost_status")?,
                    cost_reconciled_at: row.try_get("cost_reconciled_at")?,
                    verified_cost_satang: row.try_get("verified_cost_satang")?,
                })
            })
            .transpose()
        })
    }

    fn available_evidence<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar::<_, bool>(EVIDENCE_SQL)
            .bind(id)
            .bind(holding.as_str())
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn approved_period<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar::<_, bool>(APPROVED_SQL)
            .bind(holding.as_str())
            .bind(month)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn existing_provider_cost<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
        source_key: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar::<_, bool>(EXISTING_COST_SQL)
            .bind(holding.as_str())
            .bind(month)
            .bind(source_key)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn insert_provider_cost<'a>(
        &'a mut self,
        draft: &'a ValidatedProviderCost,
        holding: &'a HoldingId,
        actor: &'a BillingActor,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(INSERT_COST_SQL)
            .bind(holding.as_str())
            .bind(&draft.target_month)
            .bind(&draft.source_key)
            .bind(&draft.provider)
            .bind(&draft.statement_id)
            .bind(&draft.original_currency)
            .bind(draft.original_minor)
            .bind(draft.fx_numerator)
            .bind(draft.fx_denominator)
            .bind(draft.provider_cost_satang)
            .bind(&draft.evidence_id)
            .bind(actor.user_id.as_str())
            .bind(now.get())
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.is_some())
        })
    }

    fn provider_statement_total<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
        provider: &'a str,
        statement_id: &'a str,
        currency: &'a str,
    ) -> BillingFuture<'a, (i64, i128), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row: (i64, String) = sqlx::query_as(STATEMENT_TOTAL_SQL)
            .bind(holding.as_str())
            .bind(month)
            .bind(provider)
            .bind(statement_id)
            .bind(currency)
            .fetch_one(&mut *self.connection)
            .await?;
            let total = row.1.parse::<i128>().map_err(|_| {
                BusinessError::invalid("BILLING_SOURCE_INVALID", "Invalid statement total.")
            })?;
            Ok((row.0, total))
        })
    }

    fn insert_statement<'a>(
        &'a mut self,
        draft: &'a ValidatedStatement,
        holding: &'a HoldingId,
        actor: &'a BillingActor,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(INSERT_STATEMENT_SQL)
            .bind(holding.as_str())
            .bind(&draft.target_month)
            .bind(&draft.provider)
            .bind(&draft.statement_id)
            .bind(&draft.evidence_id)
            .bind(draft.provider_total_minor)
            .bind(&draft.original_currency)
            .bind(actor.user_id.as_str())
            .bind(now.get())
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.is_some())
        })
    }

    fn increment_account_version<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        expected_version: i64,
    ) -> BillingFuture<'a, Option<i64>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(INCREMENT_SQL)
            .bind(holding.as_str())
            .bind(expected_version)
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.map(|row| i64::from(row.get::<i32, _>("version"))))
        })
    }

    fn insert_audit<'a>(
        &'a mut self,
        entry: &'a AuditEntry<'a>,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(INSERT_AUDIT_SQL)
            .bind(format!("billing-audit-{}", entry.key))
            .bind(entry.target.as_str())
            .bind(entry.actor.user_id.as_str())
            .bind(entry.action)
            .bind(entry.reason)
            .bind(entry.details_json)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn insert_receipt<'a>(
        &'a mut self,
        key: &'a str,
        digest: &'a str,
        result_json: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(INSERT_RECEIPT_SQL)
            .bind(key)
            .bind(digest)
            .bind(result_json)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn serialized_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(RECEIPT_SQL)
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| {
                Ok::<_, Error>(ReceiptSnapshot {
                    digest: row.try_get("digest")?,
                    result_json: row.try_get("result_json")?,
                })
            })
            .transpose()
        })
    }
}

pub async fn execute_target_provider(
    connection: &mut PgConnection,
    actor: &BillingActor,
    target: &HoldingId,
    command: &crate::domain::target_provider_command::BillingTargetProviderCommand,
    now: TimestampMillis,
) -> Result<crate::domain::command::CommandReceipt, Error> {
    crate::application::target_provider_command::execute_target_provider(
        actor,
        target,
        command,
        &mut PgTargetProviderRepository::new(connection),
        now,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_lock_receipt_match_command_contract() {
        assert_eq!(DIGEST_SQL, "SELECT encode(sha256(convert_to($1,'UTF8')),'hex')");
        assert_eq!(LOCK_SQL, "SELECT pg_advisory_xact_lock(hashtextextended($1,0))");
        assert!(RECEIPT_SQL.contains("FROM billing_receipts WHERE id=$1"));
        for column in ["digest", "result_json"] {
            assert!(RECEIPT_SQL.contains(column), "{column}");
        }
    }

    #[test]
    fn meter_gate_requires_successful_platform_ai_row() {
        for fragment in [
            "FROM billing_usage_meters",
            "WHERE holding_id=$1 AND month=$2 AND source_key=$3",
            "meter_kind='ai'",
            "funding_source='erpx'",
            "request_status='succeeded'",
            "cost_reconciled_at::text",
            "verified_cost_satang::text",
        ] {
            assert!(METER_SQL.contains(fragment), "{fragment}");
        }
    }

    #[test]
    fn evidence_and_period_gates_match_frozen_period_rule() {
        assert!(EVIDENCE_SQL.contains("FROM billing_evidence"));
        assert!(EVIDENCE_SQL.contains("source_state='available'"));
        assert!(APPROVED_SQL.contains("FROM billing_target_rated_periods"));
        assert!(APPROVED_SQL.contains("state='approved'"));
        assert!(HOLDING_EXISTS_SQL.contains("FROM holding_bindings WHERE holding_id=$1"));
        assert!(ACCOUNT_SQL.contains("FROM billing_accounts WHERE holding_id=$1 FOR UPDATE"));
    }

    #[test]
    fn inserts_are_pk_conflict_guarded_for_replay() {
        for fragment in [
            "INSERT INTO billing_target_provider_costs",
            "VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
            "ON CONFLICT DO NOTHING RETURNING holding_id",
        ] {
            assert!(INSERT_COST_SQL.contains(fragment), "{fragment}");
        }
        for fragment in [
            "INSERT INTO billing_target_statements",
            "VALUES($1,$2,$3,$4,$5,$6,$7,$6,$8,$9)",
            "ON CONFLICT DO NOTHING RETURNING holding_id",
        ] {
            assert!(INSERT_STATEMENT_SQL.contains(fragment), "{fragment}");
        }
        assert!(EXISTING_COST_SQL.contains("FROM billing_target_provider_costs"));
    }

    #[test]
    fn statement_total_sums_matched_provider_costs() {
        for fragment in [
            "COUNT(*)::bigint",
            "COALESCE(SUM(original_minor),0)::text",
            "FROM billing_target_provider_costs WHERE holding_id=$1 AND month=$2",
            "AND provider=$3 AND statement_id=$4 AND original_currency=$5",
        ] {
            assert!(STATEMENT_TOTAL_SQL.contains(fragment), "{fragment}");
        }
    }

    #[test]
    fn cas_audit_receipt_match_idempotent_replay() {
        assert!(INCREMENT_SQL.contains("SET version=version+1"));
        assert!(INCREMENT_SQL.contains("WHERE holding_id=$1 AND version=$2 RETURNING version"));
        assert!(INSERT_AUDIT_SQL.contains("INSERT INTO billing_audit"));
        assert!(INSERT_AUDIT_SQL.contains("VALUES($1,$2,$3,$4,$5,$6,$7)"));
        assert!(INSERT_RECEIPT_SQL.contains("INSERT INTO billing_receipts"));
        assert!(INSERT_RECEIPT_SQL.contains("ON CONFLICT(id) DO NOTHING"));
    }

    #[test]
    fn sql_binds_stay_in_owner_order() {
        for (sql, last) in [
            (METER_SQL, 3),
            (STATEMENT_TOTAL_SQL, 5),
            (INSERT_COST_SQL, 13),
            (INSERT_STATEMENT_SQL, 9),
        ] {
            let mut previous = 0;
            for index in 1..=last {
                let needle = format!("${index}");
                if sql == INSERT_STATEMENT_SQL && index == 6 {
                    continue;
                }
                let at = sql.find(&needle).expect("bind");
                assert!(at > previous, "{needle} in {sql}");
                previous = at;
            }
        }
        assert_eq!(INSERT_STATEMENT_SQL.matches("$6").count(), 2);
    }
}
