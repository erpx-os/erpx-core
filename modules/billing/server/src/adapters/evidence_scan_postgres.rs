//! PostgreSQL adapter for native evidence scan-drain.
//!
//! This adapter is the sole owner of the scan-drain statements (the
//! former owner-write scan kinds were retired fail-closed; no transport
//! caller remains). Claim/source/mark run as single pool statements;
//! complete and retry run in one short transaction per attempt.
use crate::application::BillingFuture;
use crate::application::evidence_scan::{
    BillingEvidenceScanRepository, CompleteScan, RetryScan,
};
use crate::domain::evidence_scan::{ScanJob, lease_until};
use crate::domain::evidence_transfer::EvidenceSource;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};
use sqlx::{PgPool, Row};

type Error = PgTransactionError<BusinessError>;

pub const CLAIM_SQL: &str = "UPDATE billing_evidence_scan_attempts a SET state='running',claimed_at=$1,claim_until=$2,lease_token=$3 WHERE id=(SELECT a.id FROM billing_evidence_scan_attempts a JOIN billing_evidence e ON e.id=a.evidence_id WHERE e.holding_id=$4 AND a.state IN ('pending','running') AND a.created_at<=$1 AND (a.claim_until IS NULL OR a.claim_until<$1) ORDER BY a.created_at,a.id FOR UPDATE OF a SKIP LOCKED LIMIT 1) RETURNING *";
pub const SOURCE_SQL: &str = "SELECT * FROM billing_evidence WHERE id=$1 AND holding_id=$2";
pub const MARK_SCANNING_SQL: &str = "UPDATE billing_evidence SET source_state='scanning' WHERE id=$1 AND source_state IN ('legacy_unscanned','quarantined','scan_error')";
pub const CLEAN_ATTEMPT_SQL: &str = "UPDATE billing_evidence_scan_attempts SET state='clean',scanner_engine=$1,scanner_signature=NULL,scanner_definition_at=$2,completed_at=$3,claim_until=NULL,lease_token=NULL WHERE id=$4 AND lease_token=$5";
pub const CLEAN_EVIDENCE_SQL: &str = "UPDATE billing_evidence SET source_state='available',detected_mime=$1,scanned_at=$2,scanner_definition_at=$3 WHERE id=$4";
pub const CLEAN_EVENT_SQL: &str = "INSERT INTO billing_evidence_events(id,evidence_id,holding_id,actor,action,details_json,created_at) VALUES($1,$2,$3,'system:jobs','scan.available',$4,$5)";
pub const INFECTED_ATTEMPT_SQL: &str = "UPDATE billing_evidence_scan_attempts SET state='infected',scanner_engine=$1,scanner_signature=$2,scanner_definition_at=$3,completed_at=$4,claim_until=NULL,lease_token=NULL WHERE id=$5 AND lease_token=$6";
pub const INFECTED_EVIDENCE_SQL: &str = "UPDATE billing_evidence SET source_state='malware_rejected',detected_mime=$1,scanned_at=$2,scanner_definition_at=$3 WHERE id=$4";
pub const INFECTED_EVENT_SQL: &str = "INSERT INTO billing_evidence_events(id,evidence_id,holding_id,actor,action,details_json,created_at) VALUES($1,$2,$3,'system:jobs','scan.malware_rejected',$4,$5)";
pub const ERROR_ATTEMPT_SQL: &str = "UPDATE billing_evidence_scan_attempts SET state='error',error_code=$1,completed_at=$2,claim_until=NULL,lease_token=NULL WHERE id=$3 AND lease_token=$4";
pub const ERROR_EVIDENCE_SQL: &str = "UPDATE billing_evidence SET source_state='scan_error' WHERE id=$1";
pub const ERROR_EVENT_SQL: &str = "INSERT INTO billing_evidence_events(id,evidence_id,holding_id,actor,action,details_json,created_at) VALUES($1,$2,$3,'system:jobs','scan.error',$4,$5)";
pub const RETRY_ATTEMPT_SQL: &str = "INSERT INTO billing_evidence_scan_attempts(id,evidence_id,attempt,state,created_at) VALUES($1,$2,$3,'pending',$4) ON CONFLICT(evidence_id,attempt) DO NOTHING";

fn source(row: &sqlx::postgres::PgRow) -> Result<EvidenceSource, Error> {
    Ok(EvidenceSource {
        id: row.try_get("id")?,
        holding_id: row.try_get("holding_id")?,
        object_key: row.try_get("object_key")?,
        size: row.try_get::<i64, _>("size")?,
        sha256: row.try_get("sha256")?,
        source_state: row.try_get("source_state")?,
        mime: row.try_get("mime")?,
        filename: row.try_get("filename")?,
    })
}

#[derive(Clone)]
pub struct PgBillingEvidenceScan {
    pool: DatabasePool,
    holding_id: HoldingId,
}

impl PgBillingEvidenceScan {
    pub fn new(pool: DatabasePool, holding_id: HoldingId) -> Self {
        Self { pool, holding_id }
    }

    fn raw(&self) -> &PgPool {
        self.pool.raw()
    }
}

impl BillingEvidenceScanRepository for PgBillingEvidenceScan {
    type Error = Error;

    fn claim_scan<'a>(
        &'a mut self,
        now: TimestampMillis,
        lease: &'a str,
    ) -> BillingFuture<'a, Option<ScanJob>, Self::Error> {
        let pool = self.raw().clone();
        let holding_id = self.holding_id.clone();
        Box::pin(async move {
            let row = sqlx::query(CLAIM_SQL)
                .bind(now.get())
                .bind(lease_until(now.get()))
                .bind(lease)
                .bind(holding_id.as_str())
                .fetch_optional(&pool)
                .await?;
            row.as_ref()
                .map(|row| {
                    Ok(ScanJob {
                        id: row.try_get("id")?,
                        evidence_id: row.try_get("evidence_id")?,
                        attempt: row.try_get::<i64, _>("attempt")?,
                    })
                })
                .transpose()
        })
    }

    fn scan_source<'a>(
        &'a mut self,
        evidence_id: &'a str,
    ) -> BillingFuture<'a, Option<EvidenceSource>, Self::Error> {
        let pool = self.raw().clone();
        let holding_id = self.holding_id.clone();
        Box::pin(async move {
            let row = sqlx::query(SOURCE_SQL)
                .bind(evidence_id)
                .bind(holding_id.as_str())
                .fetch_optional(&pool)
                .await?;
            row.as_ref().map(source).transpose()
        })
    }

    fn mark_scanning<'a>(
        &'a mut self,
        evidence_id: &'a str,
    ) -> BillingFuture<'a, (), Self::Error> {
        let pool = self.raw().clone();
        Box::pin(async move {
            sqlx::query(MARK_SCANNING_SQL)
                .bind(evidence_id)
                .execute(&pool)
                .await?;
            Ok(())
        })
    }

    fn complete_scan<'a>(
        &'a mut self,
        facts: &'a CompleteScan<'a>,
    ) -> BillingFuture<'a, (), Self::Error> {
        let pool = self.raw().clone();
        let job_id = facts.job.id.clone();
        let evidence_id = facts.source.id.clone();
        let holding_id = facts.source.holding_id.clone();
        let lease = facts.lease.to_owned();
        let detected = facts.detected.to_owned();
        let event_id = facts.event_id.to_owned();
        let completed = facts.completed.get();
        let engine = facts.verdict.engine.clone();
        let signature = facts.verdict.signature.clone();
        let definition_at = facts.verdict.definition_updated_at;
        let clean = facts.verdict.clean;
        Box::pin(async move {
            let mut tx = pool.begin().await?;
            if clean {
                let details = serde_json::json!({
                    "engine": engine,
                    "definitionUpdatedAt": definition_at,
                })
                .to_string();
                sqlx::query(CLEAN_ATTEMPT_SQL)
                    .bind(&engine)
                    .bind(definition_at)
                    .bind(completed)
                    .bind(&job_id)
                    .bind(&lease)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(CLEAN_EVIDENCE_SQL)
                    .bind(&detected)
                    .bind(completed)
                    .bind(definition_at)
                    .bind(&evidence_id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(CLEAN_EVENT_SQL)
                    .bind(&event_id)
                    .bind(&evidence_id)
                    .bind(&holding_id)
                    .bind(details)
                    .bind(completed)
                    .execute(&mut *tx)
                    .await?;
            } else {
                let details = serde_json::json!({
                    "signature": signature,
                    "engine": engine,
                })
                .to_string();
                sqlx::query(INFECTED_ATTEMPT_SQL)
                    .bind(&engine)
                    .bind(&signature)
                    .bind(definition_at)
                    .bind(completed)
                    .bind(&job_id)
                    .bind(&lease)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(INFECTED_EVIDENCE_SQL)
                    .bind(&detected)
                    .bind(completed)
                    .bind(definition_at)
                    .bind(&evidence_id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(INFECTED_EVENT_SQL)
                    .bind(&event_id)
                    .bind(&evidence_id)
                    .bind(&holding_id)
                    .bind(details)
                    .bind(completed)
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
            Ok(())
        })
    }

    fn retry_scan<'a>(
        &'a mut self,
        facts: &'a RetryScan<'a>,
    ) -> BillingFuture<'a, (), Self::Error> {
        let pool = self.raw().clone();
        let job_id = facts.job.id.clone();
        let evidence_id = facts.source.id.clone();
        let holding_id = facts.source.holding_id.clone();
        let lease = facts.lease.to_owned();
        let code = facts.code.to_owned();
        let event_id = facts.event_id.to_owned();
        let completed = facts.completed.get();
        let attempt = facts.job.attempt;
        let retry_id = facts.retry_id.map(str::to_owned);
        let retry_at = facts.retry_at.get();
        Box::pin(async move {
            let details = serde_json::json!({
                "attempt": attempt,
                "code": code,
            })
            .to_string();
            let mut tx = pool.begin().await?;
            sqlx::query(ERROR_ATTEMPT_SQL)
                .bind(&code)
                .bind(completed)
                .bind(&job_id)
                .bind(&lease)
                .execute(&mut *tx)
                .await?;
            sqlx::query(ERROR_EVIDENCE_SQL)
                .bind(&evidence_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query(ERROR_EVENT_SQL)
                .bind(&event_id)
                .bind(&evidence_id)
                .bind(&holding_id)
                .bind(details)
                .bind(completed)
                .execute(&mut *tx)
                .await?;
            if let Some(retry_id) = retry_id {
                sqlx::query(RETRY_ATTEMPT_SQL)
                    .bind(retry_id)
                    .bind(&evidence_id)
                    .bind(attempt + 1)
                    .bind(retry_at)
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_shapes_are_pinned() {
        assert!(CLAIM_SQL.contains("FOR UPDATE OF a SKIP LOCKED LIMIT 1"));
        assert!(CLAIM_SQL.contains("JOIN billing_evidence e ON e.id=a.evidence_id"));
        assert!(CLAIM_SQL.contains("e.holding_id=$4"));
        assert!(CLAIM_SQL.contains("a.state IN ('pending','running')"));
        assert_eq!(SOURCE_SQL, "SELECT * FROM billing_evidence WHERE id=$1 AND holding_id=$2");
        assert!(MARK_SCANNING_SQL.contains("source_state='scanning'"));
        assert!(CLEAN_ATTEMPT_SQL.contains("state='clean'"));
        assert!(CLEAN_ATTEMPT_SQL.contains("lease_token=$5"));
        assert!(CLEAN_EVIDENCE_SQL.contains("source_state='available'"));
        assert!(CLEAN_EVENT_SQL.contains("'scan.available'"));
        assert!(INFECTED_ATTEMPT_SQL.contains("state='infected'"));
        assert!(INFECTED_EVIDENCE_SQL.contains("source_state='malware_rejected'"));
        assert!(INFECTED_EVENT_SQL.contains("'scan.malware_rejected'"));
        assert!(ERROR_ATTEMPT_SQL.contains("state='error'"));
        assert!(ERROR_EVIDENCE_SQL.contains("source_state='scan_error'"));
        assert!(ERROR_EVENT_SQL.contains("'scan.error'"));
        assert!(RETRY_ATTEMPT_SQL.contains("ON CONFLICT(evidence_id,attempt) DO NOTHING"));
        // System actor is fixed by SQL, never caller-supplied.
        for sql in [CLEAN_EVENT_SQL, INFECTED_EVENT_SQL, ERROR_EVENT_SQL] {
            assert!(sql.contains("'system:jobs'"), "{sql}");
        }
    }
}
