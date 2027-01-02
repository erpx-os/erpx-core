//! PostgreSQL adapter for the native Billing `assign-target` command.
//!
//! SQL is Billing-owned Control SQL. The caller's serializable transaction is
//! required; no commit, Stripe call, rating, invoice or Holding write occurs.
use crate::application::BillingFuture;
use crate::application::cost::{AccountSnapshot, AuditEntry, ReceiptSnapshot};
use crate::application::target_command::{AssignInsert, AssignTargetRepository};
use crate::domain::actor::BillingActor;
use crate::domain::target_command::TargetCommandPrice;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

// Retained TS owner SQL (adapters/billing_owner_write.rs) and TS lock/digest
// contracts (application/billing.ts, adapters/billing.ts): `sha256` digest,
// `billing_rd_advisory_xact_lock`, `billing_rd_receipt`, `runtime_rd_holding_exists`
// (platform control_plane HOLDING_EXISTS), `billing_rd_locked_account`,
// `current_target_price`, `selected_target_price`,
// `billing_rd_sandbox_holding`, `billing_rd_approved_rollout`,
// `assign_target_price`, `increment_account_version`,
// `record_command_audit`, `record_command_receipt`.
const DIGEST_SQL: &str = "SELECT encode(sha256(convert_to($1,'UTF8')),'hex')";
const ADVISORY_LOCK_SQL: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";
const RECEIPT_SQL: &str = "SELECT digest,result_json FROM billing_receipts WHERE id=$1";
const HOLDING_EXISTS_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM holding_bindings WHERE holding_id=$1)";
const ACCOUNT_FOR_UPDATE_SQL: &str =
    "SELECT version FROM billing_accounts WHERE holding_id=$1 FOR UPDATE";
const CURRENT_PRICE_SQL: &str = "SELECT id,effective_month FROM billing_target_prices \
     WHERE effective_month<=$1 ORDER BY effective_month DESC,id DESC LIMIT 1";
const SELECTED_PRICE_SQL: &str = "SELECT id,effective_month FROM billing_target_prices \
     WHERE id=$1 AND effective_month<=$2";
const SANDBOX_DESIGNATED_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM billing_target_sandbox_holdings WHERE holding_id=$1)";
const APPROVED_ROLLOUT_SQL: &str = "SELECT EXISTS(SELECT 1 FROM billing_target_rollout_approvals \
     WHERE holding_id=$1 AND effective_month<=$2)";
const INSERT_ASSIGNMENT_SQL: &str = "INSERT INTO billing_target_assignments\
     (holding_id,effective_month,price_id,mode,service_started_at,assigned_by,reason,created_at) \
     VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING RETURNING holding_id";
const INCREMENT_ACCOUNT_VERSION_SQL: &str = "UPDATE billing_accounts SET version=version+1 \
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

pub struct PgAssignTargetRepository<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgAssignTargetRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

impl AssignTargetRepository for PgAssignTargetRepository<'_> {
    type Error = Error;

    fn digest<'a>(&'a mut self, value: &'a str) -> BillingFuture<'a, String, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar(DIGEST_SQL)
                .bind(value)
                .fetch_one(&mut *self.connection)
                .await?)
        })
    }

    fn lock_holding<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query(ADVISORY_LOCK_SQL)
                .bind(format!("billing:{}", holding.as_str()))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn lock_command<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query(ADVISORY_LOCK_SQL)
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
            let row = sqlx::query(ACCOUNT_FOR_UPDATE_SQL)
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

    fn current_price<'a>(
        &'a mut self,
        month: &'a str,
    ) -> BillingFuture<'a, Option<TargetCommandPrice>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(CURRENT_PRICE_SQL)
                .bind(month)
                .fetch_optional(&mut *self.connection)
                .await?;
            Ok(row.map(|row| TargetCommandPrice {
                id: row.get("id"),
                effective_month: row.get("effective_month"),
            }))
        })
    }

    fn selected_price<'a>(
        &'a mut self,
        id: &'a str,
        month: &'a str,
    ) -> BillingFuture<'a, Option<TargetCommandPrice>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(SELECTED_PRICE_SQL)
                .bind(id)
                .bind(month)
                .fetch_optional(&mut *self.connection)
                .await?;
            Ok(row.map(|row| TargetCommandPrice {
                id: row.get("id"),
                effective_month: row.get("effective_month"),
            }))
        })
    }

    fn sandbox_designated<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar::<_, bool>(SANDBOX_DESIGNATED_SQL)
                .bind(holding.as_str())
                .fetch_one(&mut *self.connection)
                .await?)
        })
    }

    fn approved_rollout<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar::<_, bool>(APPROVED_ROLLOUT_SQL)
                .bind(holding.as_str())
                .bind(month)
                .fetch_one(&mut *self.connection)
                .await?)
        })
    }

    fn insert_assignment<'a>(
        &'a mut self,
        insert: AssignInsert<'a>,
    ) -> BillingFuture<'a, bool, Self::Error> {
        let AssignInsert {
            assignment,
            holding,
            price_id,
            service_started_at,
            actor,
            reason,
            now,
        } = insert;
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(INSERT_ASSIGNMENT_SQL)
                .bind(holding.as_str())
                .bind(&assignment.target_month)
                .bind(price_id)
                .bind(&assignment.target_mode)
                .bind(service_started_at)
                .bind(actor.user_id.as_str())
                .bind(reason)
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
            let row = sqlx::query(INCREMENT_ACCOUNT_VERSION_SQL)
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

pub async fn assign_target(
    connection: &mut PgConnection,
    actor: &BillingActor,
    target: &HoldingId,
    command: &crate::domain::target_command::AssignTarget,
    now: TimestampMillis,
) -> Result<crate::domain::command::CommandReceipt, Error> {
    crate::application::target_command::execute_assign_target(
        actor,
        target,
        command,
        &mut PgAssignTargetRepository::new(connection),
        now,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_command_digest_matches_ts_sha256_hex() {
        // TS: createHash('sha256').update(value).digest('hex') (UTF8 default).
        assert_eq!(
            DIGEST_SQL,
            "SELECT encode(sha256(convert_to($1,'UTF8')),'hex')"
        );
    }

    #[test]
    fn target_command_lock_sql_matches_ts_billing_rd_advisory_xact_lock() {
        // TS lockHolding(`billing:${holdingId}`) and
        // lockCommand(`billing-command:${key}`) both bind that key to
        // pg_advisory_xact_lock(hashtextextended($1,0)).
        assert_eq!(
            ADVISORY_LOCK_SQL,
            "SELECT pg_advisory_xact_lock(hashtextextended($1,0))"
        );
    }

    #[test]
    fn target_command_receipt_sql_matches_ts_billing_rd_receipt() {
        // TS: SELECT * FROM billing_receipts WHERE id=$1 (rows[0]); the
        // native projection keeps exactly the mapped digest/result_json.
        assert!(RECEIPT_SQL.contains("FROM billing_receipts WHERE id=$1"));
        for column in ["digest", "result_json"] {
            assert!(RECEIPT_SQL.contains(column), "{column}");
        }
    }

    #[test]
    fn target_command_existence_sql_matches_ts_owner_kinds() {
        // TS runtime_rd_holding_exists: SELECT 1 FROM holding_bindings
        // WHERE holding_id=$1, read as rowCount; EXISTS is the bool form.
        assert!(HOLDING_EXISTS_SQL.contains("FROM holding_bindings WHERE holding_id=$1"));
        assert!(HOLDING_EXISTS_SQL.contains("EXISTS"));
        // TS billing_rd_sandbox_holding / billing_rd_approved_rollout:
        // SELECT 1 ... read as rowCount; EXISTS keeps the same predicate.
        assert!(SANDBOX_DESIGNATED_SQL.contains("FROM billing_target_sandbox_holdings"));
        assert!(SANDBOX_DESIGNATED_SQL.contains("WHERE holding_id=$1"));
        assert!(APPROVED_ROLLOUT_SQL.contains("FROM billing_target_rollout_approvals"));
        assert!(APPROVED_ROLLOUT_SQL.contains("WHERE holding_id=$1 AND effective_month<=$2"));
    }

    #[test]
    fn target_command_account_sql_matches_ts_billing_rd_locked_account() {
        // TS: SELECT * FROM billing_accounts WHERE holding_id=$1 FOR
        // UPDATE; the native projection keeps only the mapped version.
        assert!(ACCOUNT_FOR_UPDATE_SQL.contains("FROM billing_accounts"));
        assert!(ACCOUNT_FOR_UPDATE_SQL.contains("WHERE holding_id=$1 FOR UPDATE"));
        assert!(ACCOUNT_FOR_UPDATE_SQL.contains("version"));
    }

    #[test]
    fn target_command_price_sql_matches_ts_current_and_selected() {
        // TS current_target_price: SELECT * ... WHERE effective_month<=$1
        // ORDER BY effective_month DESC,id DESC LIMIT 1.
        assert!(CURRENT_PRICE_SQL.contains("FROM billing_target_prices"));
        assert!(CURRENT_PRICE_SQL.contains("WHERE effective_month<=$1"));
        assert!(CURRENT_PRICE_SQL.contains("ORDER BY effective_month DESC,id DESC LIMIT 1"));
        // TS selected_target_price: SELECT * WHERE id=$1 AND
        // effective_month<=$2 (rows[0]; id is the primary key).
        assert!(SELECTED_PRICE_SQL.contains("WHERE id=$1 AND effective_month<=$2"));
        assert!(!SELECTED_PRICE_SQL.contains("ORDER BY"));
        for sql in [CURRENT_PRICE_SQL, SELECTED_PRICE_SQL] {
            assert!(sql.contains("id,effective_month"), "{sql}");
        }
    }

    #[test]
    fn target_command_insert_assignment_matches_ts_assign_target_price() {
        for fragment in [
            "INSERT INTO billing_target_assignments",
            "(holding_id,effective_month,price_id,mode,service_started_at,assigned_by,reason,created_at)",
            "VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING RETURNING holding_id",
        ] {
            assert!(INSERT_ASSIGNMENT_SQL.contains(fragment), "{fragment}");
        }
    }

    #[test]
    fn target_command_increment_sql_pins_cas_over_ts_increment_account_version() {
        // TS increment_account_version is the unconditional version+1; the
        // TS caller checked version under the same locks first. The native
        // CAS keeps that check and returns the new version for readback.
        assert!(INCREMENT_ACCOUNT_VERSION_SQL.contains("SET version=version+1"));
        assert!(INCREMENT_ACCOUNT_VERSION_SQL.contains("WHERE holding_id=$1 AND version=$2"));
        assert!(INCREMENT_ACCOUNT_VERSION_SQL.contains("RETURNING version"));
    }

    #[test]
    fn target_command_audit_and_receipt_match_ts_record_command_kinds() {
        // TS record_command_audit: INSERT INTO billing_audit VALUES($1..$7)
        // in table order; the native form names the same column order.
        assert!(
            INSERT_AUDIT_SQL
                .contains("(id,holding_id,actor,action,reason,details_json,created_at)")
        );
        assert!(INSERT_AUDIT_SQL.contains("VALUES($1,$2,$3,$4,$5,$6,$7)"));
        // TS record_command_receipt: INSERT INTO billing_receipts
        // VALUES($1..$4); ON CONFLICT(id) DO NOTHING makes the native
        // rows_affected==1 bool the idempotency-conflict signal.
        assert!(INSERT_RECEIPT_SQL.contains("(id,digest,result_json,created_at)"));
        assert!(INSERT_RECEIPT_SQL.contains("VALUES($1,$2,$3,$4) ON CONFLICT(id) DO NOTHING"));
    }

    #[test]
    fn target_command_sql_binds_in_owner_order() {
        for sql in [
            SELECTED_PRICE_SQL,
            APPROVED_ROLLOUT_SQL,
            INCREMENT_ACCOUNT_VERSION_SQL,
        ] {
            let first = sql.find("$1").expect("$1 bind");
            let second = sql.find("$2").expect("$2 bind");
            assert!(first < second, "{sql}");
        }
        let mut previous = 0;
        for index in 1..=8 {
            let needle = format!("${index}");
            let at = INSERT_ASSIGNMENT_SQL
                .find(&needle)
                .expect("assignment bind");
            assert!(at > previous, "{needle}");
            previous = at;
        }
    }
}
