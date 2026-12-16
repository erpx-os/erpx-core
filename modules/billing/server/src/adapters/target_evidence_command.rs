//! PostgreSQL adapter for the native Billing target evidence commands.
//!
//! SQL is Billing-owned Control SQL. The caller's serializable transaction is
//! required; no commit, Stripe call, rollout approval, rating or invoice occurs.
use crate::adapters::target_rollout::PgTargetRolloutRepository;
use crate::application::BillingFuture;
use crate::application::cost::{AccountSnapshot, AuditEntry, ReceiptSnapshot};
use crate::application::target_evidence_command::TargetEvidenceRepository;
use crate::domain::actor::BillingActor;
use crate::domain::target_evidence_command::{
    ValidatedCapacity, ValidatedOperatingCost, ValidatedTargetExtra, ValidatedTargetRollout,
};
use crate::domain::target_rollout::TargetRolloutReadiness;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

// Retained TS contracts (adapters/billing.ts nativeBillingRepository plus
// application/billing.ts command flow, hash `createHash('sha256')` hex):
// `recordOperatingCost`, `recordCapacityReview`, `recordRolloutApproval`,
// `recordTargetExtra` (caller `ports.id()` = randomUUID bound as id),
// `availableOperatingEvidence` / `availableCapacityEvidence` /
// `availableExtraEvidence`, `extraTargetAssignment`, `approvedExtraPeriod`,
// `lockHolding` / `lockCommand`, `receipt`, `lockedAccount`,
// `incrementAccountVersion`, `recordCommandAudit`, `recordCommandReceipt`.
// Native adaptations documented in the tests: EXISTS bool reads for the TS
// SELECT 1 rowCount predicates, the version CAS returning the new version,
// ON CONFLICT(id) DO NOTHING turning the receipt insert into the
// rows_affected idempotency signal, and gen_random_uuid() for the TS
// caller-bound randomUUID extra id.
const DIGEST_SQL: &str = "SELECT encode(sha256(convert_to($1,'UTF8')),'hex')";
const ADVISORY_LOCK_SQL: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";
const RECEIPT_SQL: &str = "SELECT digest,result_json FROM billing_receipts WHERE id=$1";
const HOLDING_EXISTS_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM holding_bindings WHERE holding_id=$1)";
const ACCOUNT_FOR_UPDATE_SQL: &str =
    "SELECT version FROM billing_accounts WHERE holding_id=$1 FOR UPDATE";
const AVAILABLE_EVIDENCE_SQL: &str = "SELECT EXISTS(SELECT 1 FROM billing_evidence \
     WHERE id=$1 AND holding_id=$2 AND source_state='available')";
const INSERT_OPERATING_COST_SQL: &str =
    "INSERT INTO billing_target_operating_costs\
     (holding_id,month,category,amount_satang,evidence_id,verified_by,verified_at) \
     VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT DO NOTHING RETURNING holding_id";
const INSERT_CAPACITY_SQL: &str = "INSERT INTO billing_target_capacity_reviews\
     (holding_id,effective_month,projected_original_bytes,primary_available_bytes,\
      backup_available_bytes,reserved_bytes,company_limit_bytes,evidence_id,\
      approved_by,reason,approved_at) \
     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) \
     ON CONFLICT DO NOTHING RETURNING holding_id";
const EXTRA_TARGET_ASSIGNMENT_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM billing_target_assignments \
     WHERE holding_id=$1 AND effective_month<=$2)";
const APPROVED_EXTRA_PERIOD_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM billing_target_rated_periods \
     WHERE holding_id=$1 AND month=$2 AND state='approved')";
const INSERT_TARGET_EXTRA_SQL: &str = "INSERT INTO billing_target_extras\
     (id,holding_id,month,kind,description,amount_satang,service_start,service_end,\
      evidence_id,approved_by,approval_reason,approved_at) \
     VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) \
     ON CONFLICT DO NOTHING RETURNING id";
const LOCK_ROLLOUT_SOURCES_SQL: &str = "LOCK TABLE billing_target_prices,\
     billing_target_rated_periods,billing_target_operating_costs,\
     billing_target_capacity_reviews,billing_target_rollout_approvals,\
     billing_usage_snapshots,billing_evidence \
     IN SHARE MODE";
const INSERT_ROLLOUT_APPROVAL_SQL: &str = "INSERT INTO billing_target_rollout_approvals \
     (holding_id,effective_month,shadow_month_1,shadow_month_2,\
      minimum_margin_bps,approved_by,reason,approved_at) \
     VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING \
     RETURNING holding_id";
const INCREMENT_ACCOUNT_VERSION_SQL: &str =
    "UPDATE billing_accounts SET version=version+1 \
     WHERE holding_id=$1 AND version=$2 RETURNING version";
const INSERT_AUDIT_SQL: &str =
    "INSERT INTO billing_audit(id,holding_id,actor,action,reason,details_json,created_at) \
     VALUES($1,$2,$3,$4,$5,$6,$7)";
const INSERT_RECEIPT_SQL: &str =
    "INSERT INTO billing_receipts(id,digest,result_json,created_at) \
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

pub struct PgTargetEvidenceRepository<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgTargetEvidenceRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

impl TargetEvidenceRepository for PgTargetEvidenceRepository<'_> {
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
            let row =
                sqlx::query(ACCOUNT_FOR_UPDATE_SQL)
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

    fn available_evidence<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar::<_, bool>(AVAILABLE_EVIDENCE_SQL)
            .bind(id)
            .bind(holding.as_str())
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn insert_operating_cost<'a>(
        &'a mut self,
        draft: &'a ValidatedOperatingCost,
        holding: &'a HoldingId,
        actor: &'a BillingActor,
        reason: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let _ = reason;
            let row = sqlx::query(INSERT_OPERATING_COST_SQL)
            .bind(holding.as_str())
            .bind(&draft.target_month)
            .bind(&draft.category)
            .bind(draft.amount_satang)
            .bind(&draft.evidence_id)
            .bind(actor.user_id.as_str())
            .bind(now.get())
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.is_some())
        })
    }

    fn insert_capacity<'a>(
        &'a mut self,
        draft: &'a ValidatedCapacity,
        holding: &'a HoldingId,
        actor: &'a BillingActor,
        reason: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(INSERT_CAPACITY_SQL)
            .bind(holding.as_str())
            .bind(&draft.target_month)
            .bind(draft.projected_original_bytes)
            .bind(draft.primary_available_bytes)
            .bind(draft.backup_available_bytes)
            .bind(draft.reserved_bytes)
            .bind(draft.company_limit_bytes)
            .bind(&draft.evidence_id)
            .bind(actor.user_id.as_str())
            .bind(reason)
            .bind(now.get())
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.is_some())
        })
    }

    fn extra_target_assignment<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar::<_, bool>(EXTRA_TARGET_ASSIGNMENT_SQL)
            .bind(holding.as_str())
            .bind(month)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn approved_extra_period<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar::<_, bool>(APPROVED_EXTRA_PERIOD_SQL)
            .bind(holding.as_str())
            .bind(month)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn insert_target_extra<'a>(
        &'a mut self,
        draft: &'a ValidatedTargetExtra,
        holding: &'a HoldingId,
        actor: &'a BillingActor,
        reason: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(INSERT_TARGET_EXTRA_SQL)
            .bind(holding.as_str())
            .bind(&draft.target_month)
            .bind(&draft.extra_kind)
            .bind(&draft.note)
            .bind(draft.amount_satang)
            .bind(draft.service_start)
            .bind(draft.service_end)
            .bind(&draft.evidence_id)
            .bind(actor.user_id.as_str())
            .bind(reason)
            .bind(now.get())
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.is_some())
        })
    }

    fn lock_rollout_sources<'a>(&'a mut self) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query(LOCK_ROLLOUT_SOURCES_SQL)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn rollout_readiness<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        effective_month: &'a str,
        shadow_month_1: &'a str,
        shadow_month_2: &'a str,
        minimum_margin_bps: i64,
        now: TimestampMillis,
        storage_limit: i64,
    ) -> BillingFuture<'a, TargetRolloutReadiness, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            crate::application::target_rollout::read_target_rollout_readiness_for_months(
                &mut PgTargetRolloutRepository::new(self.connection),
                holding,
                effective_month,
                shadow_month_1,
                shadow_month_2,
                minimum_margin_bps,
                now,
                storage_limit,
            )
            .await
        })
    }

    fn insert_rollout_approval<'a>(
        &'a mut self,
        draft: &'a ValidatedTargetRollout,
        holding: &'a HoldingId,
        shadow_month_1: &'a str,
        shadow_month_2: &'a str,
        actor: &'a BillingActor,
        reason: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(INSERT_ROLLOUT_APPROVAL_SQL)
            .bind(holding.as_str())
            .bind(&draft.target_month)
            .bind(shadow_month_1)
            .bind(shadow_month_2)
            .bind(draft.minimum_margin_bps)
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

pub async fn execute_target_evidence(
    connection: &mut PgConnection,
    actor: &BillingActor,
    target: &HoldingId,
    command: &crate::domain::target_evidence_command::BillingTargetEvidenceCommand,
    now: TimestampMillis,
    storage_limit: i64,
) -> Result<crate::domain::command::CommandReceipt, Error> {
    crate::application::target_evidence_command::execute_target_evidence(
        actor,
        target,
        command,
        &mut PgTargetEvidenceRepository::new(connection),
        now,
        storage_limit,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_bind(sql: &str, index: u32) -> usize {
        // "$1" is a prefix of "$10"/"$11"; only a non-digit (or end) counts.
        let needle = format!("${index}");
        let mut found = 0;
        let mut rest = sql;
        while let Some(at) = rest.find(&needle) {
            let after = &rest[at + needle.len()..];
            if !after.starts_with(|character: char| character.is_ascii_digit()) {
                found += 1;
            }
            rest = after;
        }
        found
    }

    fn assert_binds_in_order(sql: &str, count: u32) {
        let mut previous = 0;
        for index in 1..=count {
            let needle = format!("${index}");
            assert_eq!(count_bind(sql, index), 1, "{sql} {needle}");
            let at = sql.find(&needle).expect("bind");
            assert!(at > previous, "{sql} {needle}");
            previous = at;
        }
        assert_eq!(
            count_bind(sql, count + 1),
            0,
            "{sql} must stop at ${count}"
        );
    }

    #[test]
    fn target_evidence_command_digest_and_lock_sql_are_exact() {
        // TS hash: createHash('sha256').update(value).digest('hex') (UTF8).
        assert_eq!(
            DIGEST_SQL,
            "SELECT encode(sha256(convert_to($1,'UTF8')),'hex')"
        );
        // TS lockHolding(`billing:${holdingId}`) / lockCommand(`billing-command:${key}`).
        assert_eq!(
            ADVISORY_LOCK_SQL,
            "SELECT pg_advisory_xact_lock(hashtextextended($1,0))"
        );
    }

    #[test]
    fn target_evidence_command_read_sql_is_exact_ts_projection() {
        // TS receipt: SELECT * FROM billing_receipts WHERE id=$1 (rows[0]);
        // the native projection keeps exactly digest/result_json.
        assert_eq!(
            RECEIPT_SQL,
            "SELECT digest,result_json FROM billing_receipts WHERE id=$1"
        );
        assert_eq!(
            HOLDING_EXISTS_SQL,
            "SELECT EXISTS(SELECT 1 FROM holding_bindings WHERE holding_id=$1)"
        );
        // TS lockedAccount: SELECT * ... FOR UPDATE; only version is mapped.
        assert_eq!(
            ACCOUNT_FOR_UPDATE_SQL,
            "SELECT version FROM billing_accounts WHERE holding_id=$1 FOR UPDATE"
        );
    }

    #[test]
    fn target_evidence_command_evidence_predicates_are_exact_ts() {
        // TS available{Operating,Capacity,Extra}Evidence: SELECT 1 FROM
        // billing_evidence WHERE id=$1 AND holding_id=$2 AND
        // source_state='available' read as rowCount; EXISTS is the bool form.
        assert_eq!(
            AVAILABLE_EVIDENCE_SQL,
            "SELECT EXISTS(SELECT 1 FROM billing_evidence WHERE id=$1 AND holding_id=$2 AND source_state='available')"
        );
        // TS extraTargetAssignment / approvedExtraPeriod: same SELECT 1
        // predicates (effective_month<=$2; month=$2 AND state='approved').
        assert_eq!(
            EXTRA_TARGET_ASSIGNMENT_SQL,
            "SELECT EXISTS(SELECT 1 FROM billing_target_assignments WHERE holding_id=$1 AND effective_month<=$2)"
        );
        assert_eq!(
            APPROVED_EXTRA_PERIOD_SQL,
            "SELECT EXISTS(SELECT 1 FROM billing_target_rated_periods WHERE holding_id=$1 AND month=$2 AND state='approved')"
        );
    }

    #[test]
    fn target_evidence_command_insert_sql_is_exact_ts_record_kinds() {
        // TS recordOperatingCost: 7 binds, no reason column exists; the
        // native caller drops reason (the audit row still records it).
        assert_eq!(
            INSERT_OPERATING_COST_SQL,
            "INSERT INTO billing_target_operating_costs(holding_id,month,category,amount_satang,evidence_id,verified_by,verified_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT DO NOTHING RETURNING holding_id"
        );
        // TS recordCapacityReview: 11 binds in the same column order.
        assert_eq!(
            INSERT_CAPACITY_SQL,
            "INSERT INTO billing_target_capacity_reviews(holding_id,effective_month,projected_original_bytes,primary_available_bytes,backup_available_bytes,reserved_bytes,company_limit_bytes,evidence_id,approved_by,reason,approved_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT DO NOTHING RETURNING holding_id"
        );
        // TS recordRolloutApproval: 8 binds in the same column order.
        assert_eq!(
            INSERT_ROLLOUT_APPROVAL_SQL,
            "INSERT INTO billing_target_rollout_approvals (holding_id,effective_month,shadow_month_1,shadow_month_2,minimum_margin_bps,approved_by,reason,approved_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING RETURNING holding_id"
        );
    }

    #[test]
    fn target_evidence_command_extra_sql_is_exact_ts_record_target_extra() {
        // TS recordTargetExtra binds ports.id() (randomUUID) as id $1 and
        // never conflict-checks; the native form generates the same fresh
        // UUID in SQL, leaving $1..$11 for the remaining TS $2..$12 binds.
        assert_eq!(
            INSERT_TARGET_EXTRA_SQL,
            "INSERT INTO billing_target_extras(id,holding_id,month,kind,description,amount_satang,service_start,service_end,evidence_id,approved_by,approval_reason,approved_at) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT DO NOTHING RETURNING id"
        );
        assert!(!INSERT_TARGET_EXTRA_SQL.contains("$0"));
        assert!(!INSERT_TARGET_EXTRA_SQL.contains("$12"));
    }

    #[test]
    fn target_evidence_command_lock_rollout_sources_sql_is_exact() {
        // The readiness read (target_rollout adapter) reads prices, rated
        // periods, usage snapshots, operating costs, capacity reviews and
        // evidence; the approval insert writes rollout approvals. SHARE
        // mode pins exactly those tables for the serializable unit.
        assert_eq!(
            LOCK_ROLLOUT_SOURCES_SQL,
            "LOCK TABLE billing_target_prices,billing_target_rated_periods,billing_target_operating_costs,billing_target_capacity_reviews,billing_target_rollout_approvals,billing_usage_snapshots,billing_evidence IN SHARE MODE"
        );
        assert!(!LOCK_ROLLOUT_SOURCES_SQL.contains('$'));
    }

    #[test]
    fn target_evidence_command_increment_sql_pins_cas_over_ts() {
        // TS incrementAccountVersion is the unconditional version+1; the TS
        // caller checked version under the same locks first. The native CAS
        // keeps that check and returns the new version for readback.
        assert_eq!(
            INCREMENT_ACCOUNT_VERSION_SQL,
            "UPDATE billing_accounts SET version=version+1 WHERE holding_id=$1 AND version=$2 RETURNING version"
        );
    }

    #[test]
    fn target_evidence_command_audit_and_receipt_sql_are_exact() {
        // TS recordCommandAudit: INSERT INTO billing_audit VALUES($1..$7)
        // in table order; the native form names the same column order.
        assert_eq!(
            INSERT_AUDIT_SQL,
            "INSERT INTO billing_audit(id,holding_id,actor,action,reason,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)"
        );
        // TS recordCommandReceipt: INSERT INTO billing_receipts
        // VALUES($1..$4); ON CONFLICT(id) DO NOTHING makes the native
        // rows_affected==1 bool the idempotency-conflict signal.
        assert_eq!(
            INSERT_RECEIPT_SQL,
            "INSERT INTO billing_receipts(id,digest,result_json,created_at) VALUES($1,$2,$3,$4) ON CONFLICT(id) DO NOTHING"
        );
    }

    #[test]
    fn target_evidence_command_sql_binds_are_exact_and_in_ts_order() {
        assert_binds_in_order(AVAILABLE_EVIDENCE_SQL, 2);
        assert_binds_in_order(EXTRA_TARGET_ASSIGNMENT_SQL, 2);
        assert_binds_in_order(APPROVED_EXTRA_PERIOD_SQL, 2);
        assert_binds_in_order(INCREMENT_ACCOUNT_VERSION_SQL, 2);
        assert_binds_in_order(INSERT_OPERATING_COST_SQL, 7);
        assert_binds_in_order(INSERT_AUDIT_SQL, 7);
        assert_binds_in_order(INSERT_ROLLOUT_APPROVAL_SQL, 8);
        assert_binds_in_order(INSERT_RECEIPT_SQL, 4);
        assert_binds_in_order(INSERT_CAPACITY_SQL, 11);
        assert_binds_in_order(INSERT_TARGET_EXTRA_SQL, 11);
    }
}
